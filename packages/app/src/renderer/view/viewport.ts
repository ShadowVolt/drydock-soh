// SPDX-License-Identifier: MIT
// The View's canvas: a WebGL renderer over the ShipScene, the orbit camera (perspective or orthographic), the game designer's lights,
// the background, the ground grid, the selection outline and Claude's, and the browser's texture source (palette images and library textures). It draws on demand, never in a loop: render() draws now,
// invalidate() draws once on the next frame. Where WebGL can't start, it draws nothing and says so through `webgl`.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { applyOrbit, cameraBasis, FOV_DEG, frame, walkersEye, withUp, type Orbit } from './camera-math';
import { buildPrograms, drawnIn, programsOf } from './build-programs';
import { alphaKindOf, type AlphaKind, type Box, type ShipScene, type Surroundings, type TextureSource } from './ship-scene';
import { FEET_PER_METER } from '../core-root';
import { CLAUDE_DASH_PX, VIEW_ALPHA, VIEW_COLOURS } from '../theme';
import { TEXT } from '../../shared/text';
import type { LibraryTextureAnswer, OwnTextureAnswer } from '../../shared/library-texture';
import { OwnTextures, type PictureSet } from './own-textures';
import { LibraryTextures, setMaxTextureSize } from './library-textures';
import { sheetOverride } from './sheet-override';
import { gpuFaceColours } from './parity-pass';
import { liveProgramProblems, type DrawnProperties } from './face-parity';
import type { PlacedEye } from '../preview/between';
import { designerLight, DesignerRig, placeDesignerLight } from './designer-light';
import { placeAboardLight } from './room-light';
import { placeShipLight } from './ship-light';
import type { ModOverlays } from './mod-overlays';

/**
 * The selection's outline group draws after what the scene's overlays hold: three sorts first by the nearest Group's
 * renderOrder, so a child's own renderOrder never moves it past another group's. Whatever must show over the outline
 * (the UV editor's hover) sits in a Group with a higher one.
 */
export const SELECTION_OUTLINE_ORDER = 2;
const OUTLINE = VIEW_COLOURS.outline;
const OUTLINE_ACTIVE = VIEW_COLOURS.outlineActive;
/** The outline of the parts Claude just changed: violet and dashed, so it reads beside the solid amber; drawn under it. */
const OUTLINE_CLAUDE = VIEW_COLOURS.claude;
/** The ground grid: a line every metre, a stronger one every 10, fading out by this many metres from the origin. */
const GRID_HALF_M = 200;
const GRID_MAJOR_EVERY = 10;
/** Who can take it out of the view: a person standing in a room (CameraMoves.standIn). */
export type GridHider = 'stand';
// Edges sharper than this show in the outline; the flat triangles of a hull's sides don't.
const EDGE_ANGLE_DEG = 30;
// How near an axis a named view's vector must be to be taken as on it: about 2.6°, far wider than a named view's
// own error (its pitch stops 0.06° short of the pole) and far narrower than any view a person orbits to by hand.
const AXIS_SNAP = 0.999;

/**
 * `v` set exactly on the world axis it lies along, or `v` unchanged when it lies along none. A named view's camera
 * vectors come out of sines and cosines a hair off the axes; a move along X from the front view must not drift in Y.
 */
export function snapToAxis(v: readonly [number, number, number]): api.Vec3 {
  for (let i = 0; i < 3; i++) {
    if (Math.abs(v[i]!) >= AXIS_SNAP) return [0, 1, 2].map((j) => (j === i ? Math.sign(v[i]!) : 0)) as unknown as api.Vec3;
  }
  return [v[0], v[1], v[2]];
}

/**
 * Palette PNGs as textures, and the library textures from the document worker. An image is decoded by
 * createImageBitmap with no color management and its alpha unpremultiplied, as the game's Qt reader leaves gamma and
 * profile chunks unapplied (OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:3903-3929), and turned so its bottom
 * row is at v = 0 (ImageBitmap ignores flipY). One still decoding is reported by `decoding` and one that doesn't decode
 * by `failed`; either way its slot shows its library texture, as an empty texture would draw black. Each image or
 * library texture that lands is told through `loaded`.
 */
export class BrowserTextures implements TextureSource {
  private readonly cache = new Map<number, THREE.Texture>();
  private readonly kinds = new Map<number, AlphaKind>();
  private readonly failures = new Set<number>();
  private readonly inFlight = new Set<number>();
  constructor(
    private readonly loaded: () => void,
    private readonly lib: LibraryTextures | null = null,
    private readonly owns: OwnTextures | null = null,
  ) {}

  own(key: string, part: number, set: PictureSet): THREE.Texture | null {
    return this.owns?.texture(key, part, set) ?? null;
  }

  ownFailed(key: string): boolean {
    return this.owns?.failed(key) ?? false;
  }

  ownAlpha(key: string): AlphaKind | null {
    return this.owns?.alpha(key) ?? null;
  }

  ownPending(): number {
    return this.owns?.pending() ?? 0;
  }

  ownLoad(): void {
    this.owns?.startLoad();
  }

  ownStep(): void {
    this.owns?.stepped();
  }

  ownRetry(): ReadonlySet<string> {
    return this.owns?.retry() ?? new Set();
  }

  texture(slot: number, png: Uint8Array): THREE.Texture | null {
    // The Surface tab's Source view: the slot as its layers draw it, once that is whole (sheet-override.ts).
    const drawn = sheetOverride()?.texture(slot);
    if (drawn) return drawn;
    const had = this.cache.get(slot);
    if (had) return had;
    const t = new THREE.Texture();
    t.flipY = false;
    t.premultiplyAlpha = false;
    this.cache.set(slot, t);
    this.inFlight.add(slot);
    const blob = new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' });
    createImageBitmap(blob, { colorSpaceConversion: 'none', premultiplyAlpha: 'none', imageOrientation: 'flipY' }).then(
      (bmp) => {
        // A design opened meanwhile dropped this texture: the bitmap goes with it.
        if (this.cache.get(slot) !== t) return bmp.close();
        t.image = bmp;
        t.needsUpdate = true;
        this.kinds.set(slot, scanAlpha(bmp));
        this.settled(slot, t);
      },
      () => {
        if (this.cache.get(slot) !== t) return;
        this.failures.add(slot);
        this.settled(slot, t);
      },
    );
    return t;
  }

  private settled(slot: number, t: THREE.Texture): void {
    if (this.cache.get(slot) !== t) return;
    this.inFlight.delete(slot);
    this.loaded();
  }

  alpha(slot: number): AlphaKind | null {
    return (sheetOverride()?.texture(slot) ? sheetOverride()!.alpha(slot) : null) ?? this.kinds.get(slot) ?? null;
  }

  failed(slot: number): boolean {
    return this.failures.has(slot);
  }

  /** Whether the image in `slot` was asked for and has neither landed nor failed yet. */
  decoding(slot: number): boolean {
    return this.inFlight.has(slot) && !sheetOverride()?.texture(slot);
  }

  /** How many images asked for are still decoding. */
  pending(): number {
    return this.inFlight.size;
  }

  library(id: number): THREE.Texture | null {
    return this.lib?.texture(id) ?? null;
  }

  libraryAlpha(id: number): AlphaKind | null {
    return this.lib?.alpha(id) ?? null;
  }

  libraryPending(): number {
    return this.lib?.pending() ?? 0;
  }

  /** Drops the images (another design may hold others in the same slots); the library textures stay. */
  clear(): void {
    for (const t of this.cache.values()) {
      t.dispose();
      (t.image as ImageBitmap | null)?.close?.();
    }
    this.cache.clear();
    this.kinds.clear();
    this.failures.clear();
    this.inFlight.clear();
  }
}

/** What viewTextures asks the document worker for: library textures, and parts' own pictures for the design shown. */
export interface ViewTextureDoc {
  libraryTexture(texId: number, maxSize: number): Promise<LibraryTextureAnswer>;
  ownTexture?(part: number, set: PictureSet): Promise<OwnTextureAnswer>;
}

/**
 * The view's texture source: BrowserTextures with library textures and own pictures from `doc`; a status warning once
 * when a library texture or a picture is missing, and a note once per design for each Sketch whose image isn't shown.
 */
export function viewTextures(o: { loaded(): void; doc: ViewTextureDoc; warn(text: string): void; note?(text: string): void }): BrowserTextures {
  const lib = new LibraryTextures({
    fetch: (texId, maxSize) => o.doc.libraryTexture(texId, maxSize),
    arrived: () => o.loaded(),
    missing: () => o.warn(TEXT.view.libraryTexturesMissing),
  });
  const fetchOwn = o.doc.ownTexture?.bind(o.doc);
  const owns = fetchOwn
    ? new OwnTextures({
        fetch: (part, set) => fetchOwn(part, set),
        arrived: () => o.loaded(),
        missing: () => o.warn(TEXT.view.ownPicturesMissing),
        sketchMissed: (m) => (o.note ?? o.warn)(TEXT.view.sketchNotShown(m.file, m.reason)),
      })
    : null;
  return new BrowserTextures(() => o.loaded(), lib, owns);
}

/** The alpha kind of a decoded image, read back through a canvas; 'opaque' (the old drawing) where it can't be read. */
function scanAlpha(img: ImageBitmap): AlphaKind {
  try {
    const c = document.createElement('canvas');
    c.width = img.width;
    c.height = img.height;
    const g = c.getContext('2d', { willReadFrequently: true });
    if (!g || c.width === 0 || c.height === 0) return 'opaque';
    g.drawImage(img, 0, 0);
    return alphaKindOf(g.getImageData(0, 0, c.width, c.height).data);
  } catch {
    return 'opaque';
  }
}

export class Viewport {
  /** False when WebGL couldn't start: nothing draws, and picking and framing still work from the scene's boxes. */
  readonly webgl: boolean;
  private readonly renderer: THREE.WebGLRenderer | null = null;
  private readonly world = new THREE.Scene();
  private readonly persp = new THREE.PerspectiveCamera();
  private readonly orthoCam = new THREE.OrthographicCamera();
  /** The designer's suns and ambient as three lights, for the tool previews; the faces light themselves (designer-light.ts). */
  private readonly rig = new DesignerRig();
  private readonly outlines = new THREE.Group();
  private readonly outlineOf = new Map<number, { mesh: THREE.Object3D; lines: THREE.LineSegments }>();
  private readonly claudeOutlines = new THREE.Group();
  private readonly claudeOutlineOf = new Map<number, { mesh: THREE.Object3D; lines: THREE.LineSegments }>();
  private readonly claudeMat = new THREE.LineDashedMaterial({ color: OUTLINE_CLAUDE, depthTest: false, transparent: true, dashSize: 1, gapSize: 1 });
  private readonly background = backgroundTexture();
  private grid: THREE.Group;
  /** Who has the ground grid out of the view. */
  private readonly gridless = new Set<GridHider>();
  private gridFt: number;
  private claudeIds: readonly number[] = [];
  private readonly outlineMat = new THREE.LineBasicMaterial({ color: OUTLINE, depthTest: false, transparent: true });
  private readonly activeMat = new THREE.LineBasicMaterial({ color: OUTLINE_ACTIVE, depthTest: false, transparent: true });
  private highlight: { ids: readonly number[]; active: number | null } = { ids: [], active: null };
  private orbitNow: Orbit = { target: [0, 0, 0], distance: 60, yaw: 0.6, pitch: 0.35, ortho: false };
  /** Preview's eye, in place of the orbit's camera while it is set. */
  private eye: PlacedEye | null = null;
  /** What is round the running ship, as drawn last (ShipScene.surroundings). */
  private surroundings: Surroundings | null = null;
  private queued = false;
  /** The tab is shown (setShown); a hidden one draws nothing. */
  private shown = true;
  /** A draw was asked for while hidden. */
  private missed = false;
  private readonly shownHooks = new Set<() => void>();
  private size: [number, number] = [0, 0];
  /**
   * Runs just before each draw, with the camera placed: the view pane sizes the drag handles here, so they stay the
   * same size on screen however the camera moved.
   */
  beforeRender: (() => void) | null = null;
  /** Called after each draw (onAfterRender): the effect ticker schedules its next wake here. */
  private readonly afterHooks = new Set<() => void>();
  /** How many times the view has drawn: data-draws on the canvas, which the smoke reads to see an idle view stay idle. */
  private draws = 0;
  private modOverlaysRef: ModOverlays | null = null;

  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly scene: ShipScene,
    gridFt = FEET_PER_METER,
  ) {
    this.gridFt = gridFt;
    this.grid = groundGrid(gridFt);
    canvas.dataset.gridSpacing = String(this.gridSpacing()); // read by the smoke test
    let renderer: THREE.WebGLRenderer | null = null;
    try {
      renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
      renderer.setPixelRatio(Math.min(globalThis.devicePixelRatio || 1, 2));
      renderer.setClearColor(VIEW_COLOURS.backgroundBottom); // under the gradient, where it can't draw
      renderer.localClippingEnabled = true;
    } catch (err) {
      console.error('WebGL could not start', err);
      renderer = null;
    }
    this.renderer = renderer;
    this.webgl = renderer !== null;
    // A library texture larger than the GPU takes comes at the mip level that fits.
    if (renderer) setMaxTextureSize(renderer.capabilities.maxTextureSize);
    // The game designer's lights: three suns fixed in the design's frame and an ambient toward the eye, placed at each
    // draw (render). The faces work them out as the game does; the tool previews take them as three lights.
    this.world.background = this.background;
    this.world.add(this.grid);
    this.world.add(this.rig.group);
    this.outlines.renderOrder = SELECTION_OUTLINE_ORDER;
    this.claudeOutlines.renderOrder = 1;
    this.world.add(scene.root, scene.overlays, this.claudeOutlines, this.outlines);
  }

  /** What is up on the screen in place of the ship's up, whatever frames the view or looks from a side; null: the ship's. Interior's Level View sets it. */
  level: api.Vec3 | null = null;
  private leveled(o: Orbit): Orbit {
    return this.level ? withUp(o, this.level) : o;
  }

  get orbit(): Orbit {
    return this.orbitNow;
  }
  set orbit(o: Orbit) {
    this.orbitNow = o;
    this.invalidate();
  }

  /** The camera the orbit drives now (perspective or orthographic), or Preview's eye (perspective). */
  get camera(): THREE.PerspectiveCamera | THREE.OrthographicCamera {
    return this.isOrtho ? this.orthoCam : this.persp;
  }

  private get isOrtho(): boolean {
    return this.orbitNow.ortho && this.eye === null;
  }

  /**
   * Draws from `eye` instead of the orbit's camera, in perspective, until it is null again. The orbit stays as it is, so
   * the view is where it was afterwards. Queues a draw only when it is taken off: while it is set, Preview draws each picture itself.
   */
  setEye(eye: PlacedEye | null): void {
    if (this.eye === null && eye === null) return;
    this.eye = eye;
    if (eye === null) this.invalidate();
  }

  /** While Preview gets the ship ready: the picture that is there stays, and none of the running ship is drawn. */
  waits = false;

  /**
   * Asks for every program the running ship's pictures need, so that they are built beside each other and none stops the page at its first drawing. `told`: how much of it is done, 0 to 1, as it comes.
   * The answer comes when all are there. It draws nothing. Without WebGL there is nothing to wait for.
   */
  async programs(told: (share: number) => void): Promise<void> {
    const { renderer } = this;
    const round = this.scene.surroundings;
    if (!renderer || !round) return;
    const cam = this.placeCamera();
    const asked = [...round.programs(renderer, cam, this.world), buildPrograms(renderer, cam, drawnIn(this.scene.root).map((what) => ({ what, target: false, among: this.world })))];
    const seen = new Set<object>();
    let share = 0;
    const tell = (): void => {
      let left = 0;
      for (const p of programsOf(renderer)) {
        if (p.isReady?.() !== false) continue;
        seen.add(p);
        left++;
      }
      if (seen.size) told((share = Math.max(share, 1 - left / seen.size)));
    };
    tell();
    const timer = setInterval(tell, 100);
    try {
      await Promise.all(asked);
      // What came aboard meanwhile (the people): asked for in the first picture it would stop the page until all of that picture is done.
      await buildPrograms(renderer, cam, drawnIn(this.scene.root).map((what) => ({ what, target: false, among: this.world })));
    } finally {
      clearInterval(timer);
    }
  }

  /** Has programs built that a later picture will need; `build` gets the scene whose lights they will stand in. Without WebGL: nothing. */
  buildAhead(build: (renderer: THREE.WebGLRenderer, camera: THREE.Camera, world: THREE.Scene) => void): void {
    if (this.renderer) build(this.renderer, this.placeCamera(), this.world);
  }

  /** The WebGL renderer, for a one-off pass such as the depth read (depth-pass.ts); null without WebGL. */
  get gl(): THREE.WebGLRenderer | null {
    return this.renderer;
  }

  /** The camera placed for the view as it is now, its matrices current. */
  placedCamera(): THREE.PerspectiveCamera | THREE.OrthographicCamera {
    return this.placeCamera();
  }

  /** The parity check's GPU half (parity-pass.ts) on part `part`'s probes; null when WebGL didn't start. */
  gpuFaceColours(part: number, probes: readonly { face: number; uv: readonly [number, number] }[], light = 1): ReturnType<typeof gpuFaceColours> | null {
    return this.renderer ? gpuFaceColours(this.renderer, this.scene, part, probes, light) : null;
  }

  /**
   * The parity check's live-program check: the view drawn now, then each look material's compiled program checked
   * against the material as it is (face-parity.ts liveProgramProblems); null when WebGL didn't start.
   */
  liveProgram(): ReturnType<typeof liveProgramProblems> | null {
    if (!this.renderer) return null;
    this.render();
    return liveProgramProblems(this.scene.lookMaterialList(), this.renderer.properties as unknown as DrawnProperties, this.scene.wornInSight());
  }

  /** Mounts or replaces the shared editor `ModOverlays` group under `scene.overlays` (hidden automatically during Preview). */
  attachModOverlays(overlays: ModOverlays | null): void {
    if (this.modOverlaysRef === overlays) return;
    this.modOverlaysRef?.group.removeFromParent();
    this.modOverlaysRef = overlays;
    if (overlays) this.scene.overlays.add(overlays.group);
    this.invalidate();
  }

  /** The currently mounted `ModOverlays` instance, if any. */
  get modOverlays(): ModOverlays | null {
    return this.modOverlaysRef;
  }

  /** The canvas's size in CSS pixels, as last laid out. */
  get cssSize(): readonly [number, number] {
    return this.size;
  }

  get aspect(): number {
    return this.size[1] > 0 ? this.size[0] / this.size[1] : NaN;
  }

  /** The canvas was laid out at `w`×`h` CSS pixels. */
  resize(w: number, h: number): void {
    this.size = [w, h];
    this.renderer?.setSize(w, h, false);
    this.invalidate();
  }

  frameAll(): void {
    this.orbit = this.leveled(frame(this.orbitNow, this.scene.frameBox(true), this.aspect)); // the shown parts (hidden ones and local view's rest left out)
  }

  /** Where one begins who starts Preview from this view. */
  walkersEye(): api.Vec3 {
    return walkersEye(this.orbitNow, this.scene.frameBox(true), this.aspect, eyeFovDeg(this.aspect));
  }

  /** Fits `box` (a problem's parts and points, say). Named apart from ShipScene.frameBox, which works out a box. */
  frameOn(box: Box): void {
    this.orbit = this.leveled(frame(this.orbitNow, box, this.aspect));
  }

  /** Fits parts `ids`; with none of them drawn the view stays where it is. */
  frameSelected(ids: readonly number[]): void {
    const box = ids.length ? this.scene.boxOf(ids) : null;
    if (box) this.orbit = this.leveled(frame(this.orbitNow, box, this.aspect));
  }

  /** The ray from the eye through `px` (CSS pixels from the canvas's top left). */
  ray(px: readonly [number, number]): THREE.Ray {
    const cam = this.placeCamera();
    const [w, h] = this.size;
    const ndc = new THREE.Vector2(w > 0 ? (px[0] / w) * 2 - 1 : 0, h > 0 ? 1 - (px[1] / h) * 2 : 0);
    const caster = new THREE.Raycaster();
    caster.setFromCamera(ndc, cam);
    return caster.ray.clone();
  }

  /** Where world point `p` falls on the canvas, CSS pixels from the top left. */
  project(p: api.Vec3): [number, number] {
    const cam = this.placeCamera();
    const v = new THREE.Vector3(p[0], p[1], p[2]).project(cam);
    return [((v.x + 1) / 2) * this.size[0], ((1 - v.y) / 2) * this.size[1]];
  }

  /** Whether world point `p` lies in front of the camera, where project() places it truly. */
  inFront(p: api.Vec3): boolean {
    const cam = this.placeCamera();
    return new THREE.Vector3(p[0], p[1], p[2]).applyMatrix4(cam.matrixWorldInverse).z < 0;
  }

  /** The camera's right, up and back (toward the viewer) as world unit vectors. */
  basis(): { right: api.Vec3; up: api.Vec3; toward: api.Vec3 } {
    return cameraBasis(this.placeCamera());
  }

  /** Feet across the screen per CSS pixel at world point `p`'s depth. */
  feetPerPixelAt(p: api.Vec3): number {
    const cam = this.placeCamera();
    const h = this.size[1] || 1;
    if (this.isOrtho) return (this.orthoCam.top - this.orthoCam.bottom) / h;
    const depth = new THREE.Vector3(p[0], p[1], p[2]).applyMatrix4(cam.matrixWorldInverse).z * -1;
    return (2 * Math.max(depth, 1e-6) * Math.tan((this.persp.fov * Math.PI) / 360)) / h;
  }

  /** Outlines parts `ids`, the active one brighter. */
  setHighlight(ids: readonly number[], active: number | null): void {
    this.highlight = { ids: [...ids], active };
    this.invalidate();
  }

  /** Outlines parts `ids` in Claude's colour, under the selection's outline. Named apart from ShipScene.setMarkers. */
  setClaudeMarks(ids: readonly number[]): void {
    this.claudeIds = [...ids];
    this.invalidate();
  }

  /**
   * Whether the view's tab is the one its window shows. A hidden tab's page keeps running (a hidden view still draws in
   * Electron), so it queues no frame while hidden and draws once when shown again if anything changed meanwhile.
   */
  setShown(shown: boolean): void {
    this.shown = shown;
    if (shown && this.missed) {
      this.missed = false;
      this.invalidate();
    }
    for (const fn of [...this.shownHooks]) fn();
  }

  /** Calls `fn` each time the tab is shown or hidden (setShown); answers what stops it. */
  onShown(fn: () => void): () => void {
    this.shownHooks.add(fn);
    return () => void this.shownHooks.delete(fn);
  }

  /** Whether the view's tab is the one its window shows (setShown). */
  get isShown(): boolean {
    return this.shown;
  }

  /** Calls `fn` after each draw; answers what stops it. */
  onAfterRender(fn: () => void): () => void {
    this.afterHooks.add(fn);
    return () => void this.afterHooks.delete(fn);
  }

  /** Draws on the next frame (several calls in one frame draw once); while the tab is hidden, once it is shown again. */
  invalidate(): void {
    if (this.queued || !this.renderer) return;
    if (!this.shown) {
      this.missed = true;
      return;
    }
    this.queued = true;
    requestAnimationFrame(() => {
      this.queued = false;
      this.render();
    });
  }

  render(): void {
    if (!this.renderer || this.size[0] <= 0 || this.size[1] <= 0) return;
    const cam = this.placeCamera();
    // While Preview runs the ship nothing of the editor's is drawn. It is worked out at each draw, so leaving has nothing to put back.
    const running = this.scene.running;
    if (running && this.waits) return;
    for (const o of [this.outlines, this.claudeOutlines, this.scene.overlays]) o.visible = !running;
    this.grid.visible = !running && this.gridless.size === 0;
    this.surround(running ? this.scene.surroundings : null);
    if (running) {
      this.scene.root.updateMatrixWorld();
      placeAboardLight(this.scene.root.matrixWorld, cam.matrixWorldInverse);
      this.beforeRender?.(); // the surface effects' clock goes on
      this.surroundings?.before(this.renderer, cam);
      this.renderer.render(this.world, cam);
      this.drew();
      return;
    }
    const t = this.eye ? ([0, 0, 0] as const) : this.orbitNow.target;
    // The suns stay in the design's frame whatever the camera does; the ambient's up is the eye's back.
    this.scene.root.updateMatrixWorld();
    placeDesignerLight(designerLight(), this.scene.root.matrixWorld, cam.matrixWorldInverse);
    placeShipLight(this.scene.root.matrixWorld, cam.matrixWorldInverse);
    this.rig.place(this.scene.root.matrixWorld, this.basis().toward);
    this.syncOutlines();
    // Claude's dashes are measured in feet along the lines: sized here to 4 px on, 3 px off at the target's depth.
    // Known limit: nearer or farther than the target, perspective makes them longer or shorter, and a scaled part's
    // dashes scale with it (the distances are in the part's own units). Fine for telling them from the solid amber; a
    // screen-space dash in the line shader would fix it if it ever matters.
    const ftPerPx = this.feetPerPixelAt(t);
    this.claudeMat.dashSize = CLAUDE_DASH_PX.dash * ftPerPx;
    this.claudeMat.gapSize = CLAUDE_DASH_PX.gap * ftPerPx;
    this.beforeRender?.();
    this.renderer.render(this.world, cam);
    this.drew();
  }

  /** Puts what is round the running ship in the world, or takes it out again and gives the editor's background back. */
  private surround(s: Surroundings | null): void {
    this.world.background = s?.sky ?? this.background;
    if (s === this.surroundings) return;
    this.surroundings?.group.removeFromParent();
    this.surroundings = s;
    if (s) this.world.add(s.group);
  }

  private drew(): void {
    this.canvas.dataset.draws = String(++this.draws);
    for (const fn of [...this.afterHooks]) fn();
  }

  /**
   * The view as a PNG, at the canvas's size in device pixels (its CSS size times the pixel ratio): drawn once now, as
   * it is on screen (display mode, outlines, the 3D cursor and the handles in; the axis gizmo is a page element and
   * stays out), and read in the same task, so the drawing buffer needs no keeping. Throws where nothing can be drawn
   * (no WebGL, no size) or the canvas gives no image.
   */
  async snapshotPng(): Promise<Uint8Array> {
    if (!this.renderer || this.size[0] <= 0 || this.size[1] <= 0) throw new Error('The view cannot be drawn');
    this.render();
    const blob = await new Promise<Blob | null>((done) => this.canvas.toBlob(done, 'image/png'));
    if (!blob) throw new Error('The canvas gave no image');
    return new Uint8Array(await blob.arrayBuffer());
  }

  /** Takes the ground grid out of the view for `by`, or lets it back: it is drawn while nobody has it out. */
  hideGrid(by: GridHider, on: boolean): void {
    if (this.gridless.has(by) === on) return;
    if (on) this.gridless.add(by);
    else this.gridless.delete(by);
    this.invalidate();
  }

  /** The grid's lines at `ft` apart (the grid size setting); a size already drawn is left. */
  setGrid(ft: number): void {
    if (ft === this.gridFt) return;
    this.world.remove(this.grid);
    this.disposeGrid();
    this.grid = groundGrid((this.gridFt = ft));
    this.canvas.dataset.gridSpacing = String(this.gridSpacing());
    this.world.add(this.grid);
    this.invalidate();
  }

  /** The spacing of the drawn grid's thin lines in feet, read from its geometry (the smoke test checks it). */
  gridSpacing(): number {
    const pos = (this.grid.children[0] as THREE.LineSegments).geometry.getAttribute('position');
    const xs = new Set<number>();
    for (let i = 0; i < pos.count; i += 2) if (pos.getX(i) === pos.getX(i + 1)) xs.add(Math.round(pos.getX(i) * 1e6) / 1e6);
    const at = [...xs].sort((a, b) => a - b).filter((x) => x > 0);
    return at.length > 1 ? at[1]! - at[0]! : NaN;
  }

  private disposeGrid(): void {
    for (const c of this.grid.children) {
      const l = c as THREE.LineSegments;
      l.geometry.dispose();
      (l.material as THREE.Material).dispose();
    }
  }

  dispose(): void {
    this.modOverlaysRef?.dispose();
    this.modOverlaysRef = null;
    for (const { lines } of this.outlineOf.values()) lines.geometry.dispose();
    this.outlineOf.clear();
    for (const { lines } of this.claudeOutlineOf.values()) lines.geometry.dispose();
    this.claudeOutlineOf.clear();
    this.claudeMat.dispose();
    this.background.dispose();
    this.disposeGrid();
    this.outlineMat.dispose();
    this.activeMat.dispose();
    this.renderer?.dispose();
  }

  private placeCamera(): THREE.PerspectiveCamera | THREE.OrthographicCamera {
    const cam = this.camera;
    if (this.eye) applyEye(this.persp, this.eye, this.aspect);
    else applyOrbit(cam, this.orbitNow, this.aspect);
    return cam;
  }

  private syncOutlines(): void {
    this.syncSet(this.outlines, this.outlineOf, this.highlight.ids.filter((id) => this.scene.inSight(id)), (id) => (id === this.highlight.active ? this.activeMat : this.outlineMat));
    this.syncSet(this.claudeOutlines, this.claudeOutlineOf, this.claudeIds, () => this.claudeMat);
  }

  /** An outline follows each wanted part's mesh, rebuilt when the mesh is a new one, and its preview matrix. */
  private syncSet(
    group: THREE.Group,
    have: Map<number, { mesh: THREE.Object3D; lines: THREE.LineSegments }>,
    ids: readonly number[],
    material: (id: number) => THREE.LineBasicMaterial | THREE.LineDashedMaterial,
  ): void {
    const want = new Set(ids);
    for (const [id, o] of have) {
      const mesh = this.scene.object(id);
      if (!want.has(id) || mesh !== o.mesh) {
        group.remove(o.lines);
        o.lines.geometry.dispose();
        have.delete(id);
      }
    }
    for (const id of want) {
      const mesh = this.scene.object(id) as THREE.Mesh | null;
      if (!mesh) continue;
      let o = have.get(id);
      if (!o) {
        const lines = new THREE.LineSegments(new THREE.EdgesGeometry(mesh.geometry, EDGE_ANGLE_DEG), this.outlineMat);
        lines.matrixAutoUpdate = false;
        lines.renderOrder = group.renderOrder;
        group.add(lines);
        o = { mesh, lines };
        have.set(id, o);
      }
      const mat = material(id);
      // Dashes need each line's distance along it, worked out once per outline, the first time it is drawn dashed.
      if (mat instanceof THREE.LineDashedMaterial && !o.lines.geometry.getAttribute('lineDistance')) o.lines.computeLineDistances();
      o.lines.material = mat;
      o.lines.matrix.copy(mesh.matrix);
      o.lines.matrixWorldNeedsUpdate = true;
    }
  }
}

/** How far Preview's eye sees, in feet. */
const EYE_FAR_FT = 100_000;

/** The game's angle of view from top to bottom, in degrees, unless the player sets another from 40 to 90 (OpenShoresMain@063e763 src/lib/global/core/auglobal.cpp:184-186). */
const EYE_FOV_DEG = 60;

/** The same angle for a view `aspect` times as wide as high, less only where the game takes the width to come to over half a turn (OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:3824-3836, WindowFieldOfViewY, whose aspect is height over width). */
const eyeFovDeg = (aspect: number): number => Math.min(EYE_FOV_DEG, 180 / aspect);

/** Puts `cam` where Preview's eye is. The next applyOrbit sets all of it back. */
function applyEye(cam: THREE.PerspectiveCamera, eye: PlacedEye, aspect: number): void {
  if (!(aspect > 0)) return;
  eye.at.decompose(cam.position, cam.quaternion, cam.scale);
  cam.near = eye.near;
  cam.far = EYE_FAR_FT;
  cam.fov = eyeFovDeg(aspect);
  cam.aspect = aspect;
  cam.updateProjectionMatrix();
  cam.updateMatrixWorld(true);
}

/** The view's background: the brief's vertical gradient, top to bottom, as a texture three.js stretches over the view. */
function backgroundTexture(): THREE.DataTexture {
  const rows = 64;
  const channels = (hex: number): number[] => [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255];
  const top = channels(VIEW_COLOURS.backgroundTop);
  const bottom = channels(VIEW_COLOURS.backgroundBottom);
  const data = new Uint8Array(rows * 4);
  for (let r = 0; r < rows; r++) {
    // Row 0 is the texture's bottom. The blend is in sRGB, as a CSS gradient's.
    const f = r / (rows - 1);
    data.set([...bottom.map((c, i) => Math.round(c + (top[i]! - c) * f)), 255], r * 4);
  }
  const t = new THREE.DataTexture(data, 1, rows);
  t.colorSpace = THREE.SRGBColorSpace;
  t.magFilter = THREE.LinearFilter;
  t.minFilter = THREE.LinearFilter;
  t.needsUpdate = true;
  return t;
}

/**
 * The ground grid on z = 0 (§2.4): thin lines every `step` feet (the grid size setting), stronger ones every tenth, and the X and Y axis lines in their
 * colours. Each line fades out toward the grid's edge, as Blender's grid fades into the distance, so the far lines
 * don't pile up into a bright band at the horizon. It is drawn first and writes no depth, so every part draws over it;
 * it is in the world, not the ship's scene, so picking and framing never see it.
 */
export function groundGrid(step: number): THREE.Group {
  const g = new THREE.Group();
  const end = GRID_HALF_M * step;
  const piece = GRID_MAJOR_EVERY * step; // each line is drawn in 10 m pieces, each end with its own fade
  const fade = (x: number, y: number): number => Math.max(0, 1 - Math.hypot(x, y) / end);
  /** A line from (x0, y0) to (x1, y1) as pieces, with each end's alpha: `opacity` at the origin, 0 at the edge. */
  const line = (pos: number[], alpha: number[], x0: number, y0: number, x1: number, y1: number, opacity: number): void => {
    const n = Math.ceil(Math.hypot(x1 - x0, y1 - y0) / piece);
    for (let k = 0; k < n; k++) {
      const [ax, ay] = [x0 + ((x1 - x0) * k) / n, y0 + ((y1 - y0) * k) / n];
      const [bx, by] = [x0 + ((x1 - x0) * (k + 1)) / n, y0 + ((y1 - y0) * (k + 1)) / n];
      pos.push(ax, ay, 0, bx, by, 0);
      alpha.push(opacity * fade(ax, ay), opacity * fade(bx, by));
    }
  };
  const lines = (draw: (pos: number[], alpha: number[]) => void, colour: number): THREE.LineSegments => {
    const pos: number[] = [];
    const alpha: number[] = [];
    draw(pos, alpha);
    const c = new THREE.Color(colour);
    const rgba = alpha.flatMap((a) => [c.r, c.g, c.b, a]);
    const geo = new THREE.BufferGeometry();
    geo.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
    geo.setAttribute('color', new THREE.Float32BufferAttribute(rgba, 4));
    const l = new THREE.LineSegments(geo, new THREE.LineBasicMaterial({ vertexColors: true, transparent: true, depthWrite: false }));
    l.renderOrder = -1;
    return l;
  };
  const grid = (major: boolean, opacity: number) => (pos: number[], alpha: number[]): void => {
    for (let i = -GRID_HALF_M; i <= GRID_HALF_M; i++) {
      if (i === 0 || (i % GRID_MAJOR_EVERY === 0) !== major) continue; // the axis lines take i = 0
      const at = i * step;
      line(pos, alpha, at, -end, at, end, opacity);
      line(pos, alpha, -end, at, end, at, opacity);
    }
  };
  g.add(
    lines(grid(false, VIEW_ALPHA.grid), VIEW_COLOURS.grid),
    lines(grid(true, VIEW_ALPHA.gridMajor), VIEW_COLOURS.gridMajor),
    lines((pos, alpha) => line(pos, alpha, -end, 0, end, 0, VIEW_ALPHA.axisLine), VIEW_COLOURS.axisX),
    lines((pos, alpha) => line(pos, alpha, 0, -end, 0, end, VIEW_ALPHA.axisLine), VIEW_COLOURS.axisY),
  );
  return g;
}

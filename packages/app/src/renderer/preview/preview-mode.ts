// SPDX-License-Identifier: MIT
// Preview as a mode of the page: how it is entered and left, and what goes round while it runs.
//
// **Leaving gives back the view, the selection and the tab because Preview never touches them.** The camera is laid over the
// view's own (Viewport.setEye) and taken off again; every key and press is Preview's own, so nothing under it moves; and the steps
// of the design are held back from the drawing (StepGate.hold). There is nothing to restore, so nothing to restore wrongly.
//
// The rest of the page is out of sight meanwhile, in its place (play/whole-window.ts), and what the keys do is there to click while the
// cursor is free (play/bar.ts).
//
// **The design may change meanwhile** (Claude works on, or another program changed a texture's file). The step is made as ever; the
// ship that runs is the one the user entered, and so is its picture: walls that stop them are the walls they see. A line says so,
// with the key that starts again, where they stand, in the design as it is now. On leaving, the drawing catches up. Another
// design in the tab ends the run. **Volumes and the parts' quality are the exception:** nothing drawn goes by them, so the ship that
// runs takes them as it flies, whoever made the step: a slider of Tune, an undo, or Claude.
//
// Prior art: Unreal's Play In Editor (a copy of the level runs, Esc gives the editor back as it was, "Keep Simulation Changes" is
// a separate act) and Blender's Walk Navigation, whose keys and lock view/camera-moves.ts has.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { op, PREVIEW_STEER, PREVIEW_VIEWS, type PreviewBody, type PreviewDoes, type PreviewFrame, type PreviewLine, type PreviewPanelKey, type PreviewPerson, type PreviewViews, type PreviewWorld } from '@drydock-soh/core-rs';
import { actionFor, ctrlHeld, digitOf, isPreviewNpcFallbackKey, STATION_CONTEXTS, withKeys, type ActionId, type Binding, type KeyContext, type KeySet } from '../../shared/keys';
import type { PreviewEntry, PreviewSays, PreviewWish } from '../../shared/preview-protocol';
import { TEXT } from '../../shared/text';
import { controlTakes, PlayBar, type BarState, type PlayWindowId } from '../play/bar';
import { besideShip, type StartChoices } from '../play/start';
import { PlaySteps } from '../play/steps';
import { TunePanel, type MakeSliders } from '../play/tune-panel';
import { WholeWindow } from '../play/whole-window';
import type { MessageKind, StatusFn } from '../status-message';
import { pastStates } from '../past-states';
import { inField } from '../typing';
import type { Orbit } from '../view/camera-math';
import type { ShipScene } from '../view/ship-scene';
import { grabWindow, swallowClicks } from '../view/window-grab';
import type { DocumentHost } from '../worker-host';
import { AboardLight } from './aboard-light';
import { Between, threeOf, type PlacedEye } from './between';
import { FIRST_CHOICES, nextChoice, viewsAfter, type PersonView, type ViewStep } from './choices';
import { Chat } from './chat';
import { knowsAll, lineOf } from './crew-lines';
import { escape, eyesOf, leftBehind, lockLost, overWindow } from './leaving';
import { FightPanel, type PickedTarget } from './fight-panel';
import { FightView } from './fight-view';
import { FlyingWorld } from './flying';
import { firstDrawn, type CloudChoice, type PlanetChoice } from './planet-level';
import type { PlanetsPatch } from '../play/planet-rows';
import { startGround, type GroundPort } from './ground-link';
import { CrewList, type CrewPlace } from './crew-list';
import { Hud } from './hud';
import { MissionWindow } from './mission-window';
import type { ModFeatureCatalog } from '../../shared/mods/protocol';
import type { ModFeatureRegistry } from '../mods/feature-registry';
import { ModDisplays, type DisplayPackInput } from './mod-displays';
import { People } from './people';
import { planetPrograms } from './programs';
import { START, type PreviewPort, type StartPreview } from './preview-link';
import { ShipRunning } from './ship-running';
import { CHAIR_ACTION, CHAIR_KINDS, cannotText, seatOf, SideButtons, sideEntries, type ChairKind, type SideDoes } from './side-buttons';
import { starlight } from './sky';
import { onPanel, panelFiles, SeatedHands, StationsView } from './stations-view';
import { personName, UnitWindow } from './unit-window';
import { Wishes } from './wishes';

/** What the page lends Preview. */
export interface PreviewDeps {
  /** The view's element (#view); its canvas takes the pointer. `data-preview` on the body says the state, for the style sheet and a test. */
  readonly element: HTMLElement;
  readonly scene: ShipScene;
  readonly viewport: {
    orbit: Orbit;
    readonly cssSize: readonly [number, number];
    basis(): { toward: api.Vec3 };
    /** Where one stands who begins where the view is (camera-math.ts walkersEye). */
    walkersEye(): api.Vec3;
    ray(px: readonly [number, number]): THREE.Ray;
    placedCamera(): THREE.Camera;
    readonly gl: { readonly domElement: { readonly height: number } } | null;
    setEye(eye: PlacedEye | null): void;
    render(): void;
    /** Keeps the editor's picture while the ship is made ready (viewport.ts). */
    waits?: boolean;
    /** Asks for all programs of the running ship's pictures. Left out: they are built at their first drawing, and Preview begins at once. */
    programs?(told: (share: number) => void): Promise<void>;
    buildAhead?(build: (renderer: THREE.WebGLRenderer, camera: THREE.Camera, world: THREE.Scene) => void): void;
  };
  host(): DocumentHost;
  /** Holds the design's steps back from the drawing, or lets them through again (StepGate.hold). */
  holdSteps(on: boolean): void;
  /** The place to begin at for somebody who stands on a floor and whose eyes are in another space than their feet (room-down.ts placeOverFeet); null: where the view is. */
  stands?(): api.Vec3 | null;
  /** The drawn surface along a ray, as the editor's view has it (landing.ts partHit). */
  surface(ray: THREE.Ray): { readonly point: api.Vec3 } | null;
  /** Selects one part in object mode, for leaving onto it. */
  select(part: number): void;
  /** The user moved the camera themselves (ViewPane.cameraMoved). */
  cameraMoved(): void;
  keymap(): readonly Binding[];
  /** The body the user walks in (Settings.previewBody, previewCharacter), whether they have a character of their own, and the saving of the choice. */
  body(): PreviewBody;
  hasCharacter(): boolean;
  saveBody(body: 'default' | 'mine'): void;
  /** The set of keys in use (Settings.previewKeys), which `keymap` goes by, and the saving of another. */
  keys(): KeySet;
  saveKeys(keys: KeySet): void;
  /** How far off the views are (Settings.previewViews) and how strong the head-up display (previewHudStrength), and the saving of each. */
  views(): PreviewViews;
  saveViews(views: PreviewViews): void;
  hudStrength(): number;
  saveHudStrength(strength: number): void;
  /** How much of the planets is drawn, and which clouds (Settings.previewPlanets, previewClouds); a run goes by them picture by picture. */
  planets(): PlanetChoice;
  clouds(): CloudChoice;
  savePlanets(patch: PlanetsPatch): void;
  /** Main is to leave every key to the page, or not (window.drydock.previewHasKeys). */
  hasKeys(on: boolean): void;
  name(part: number): string;
  status: StatusFn;
  /** The number of the place that space shows (DrydockBridge.skyPlace). */
  skyPlace(): Promise<number>;
  /** Where the ship and the user begin, and the enemy (play/start.ts). */
  readonly start: StartChoices;
  /** The Systems tab's sliders, for Tune; null: there are none, and no Tune. */
  readonly sliders: MakeSliders | null;
  /** The guide panel, which the user may call over the running ship; null without one. */
  guide(): { shown(): boolean; toggle(): void } | null;
  /** The list of keys, at Play's part of it and with the keys in it; or as it was before. */
  keyList(on: boolean): void;
  /** Optional shared ModFeatureRegistry for loading enabled declarative display packs live in Preview. */
  readonly modRegistry?: ModFeatureRegistry;
  /** The run is over: what waited for it may go on. */
  ended(): void;
}

/** One run, from the entering to the leaving. */
interface Running {
  readonly host: DocumentHost;
  /** The design it began with, whose parts it has and is drawn with. */
  readonly design: api.Design;
  readonly port: PreviewPort | null;
  readonly ship: ShipRunning;
  readonly light: AboardLight;
  readonly hud: Hud;
  readonly wishes: Wishes;
  readonly between: Between;
  /** The world outside, from 'entered' on. */
  world: FlyingWorld | null;
  /** The thread its ground comes from in a world that is `planet` (PLANET.md); it is started with the ship's. */
  ground: GroundPort | null;
  /** The fight in it, from then on too. */
  fightView: FightView | null;
  readonly people: People;
  readonly crew: CrewList;
  readonly chat: Chat;
  readonly mission: MissionWindow;
  readonly units: UnitWindow;
  readonly fight: FightPanel;
  readonly tune: TunePanel | null;
  readonly bar: PlayBar;
  readonly side: SideButtons;
  readonly stations: StationsView;
  readonly seated: SeatedHands;
  readonly modsGroup?: THREE.Group;
  readonly mods?: ModDisplays;
}

/** What the keys of the helm that are held do (PREVIEW_STEER's bits); the game's are in keys.ts. */
const STEERS: Readonly<Partial<Record<ActionId, number>>> = Object.freeze({
  'preview.helm.pitchUp': PREVIEW_STEER.pitchUp,
  'preview.helm.pitchDown': PREVIEW_STEER.pitchDown,
  'preview.helm.turnLeft': PREVIEW_STEER.turnLeft,
  'preview.helm.turnRight': PREVIEW_STEER.turnRight,
  'preview.helm.rollLeft': PREVIEW_STEER.rollLeft,
  'preview.helm.rollRight': PREVIEW_STEER.rollRight,
  'preview.helm.ahead': PREVIEW_STEER.ahead,
  'preview.helm.back': PREVIEW_STEER.back,
  'preview.helm.left': PREVIEW_STEER.left,
  'preview.helm.right': PREVIEW_STEER.right,
  'preview.helm.thrustUp': PREVIEW_STEER.up,
  'preview.helm.thrustDown': PREVIEW_STEER.down,
  'preview.helm.brakes': PREVIEW_STEER.brakes,
  'preview.helm.brakesAcross': PREVIEW_STEER.brakesAcross,
});
/** Those that press a control of the panel once, by the core's names. */
const PRESSES: Readonly<Partial<Record<ActionId, PreviewPanelKey>>> = Object.freeze({
  'preview.helm.allStop': 'allStop',
  'preview.helm.throttleUp': 'throttleUp',
  'preview.helm.throttleDown': 'throttleDown',
  'preview.helm.throttleFull': 'throttleFull',
  'preview.helm.throttleFullBack': 'throttleFullBack',
  'preview.helm.moorings': 'moorings',
  'preview.helm.headlight': 'headlight',
  'preview.helm.navigationLights': 'navigationLights',
  'preview.helm.beacons': 'beacons',
  'preview.helm.strobes': 'strobes',
  'preview.helm.gear': 'gear',
  'preview.helm.drive': 'drive',
  'preview.helm.driveHold': 'driveHold',
  'preview.helm.plant': 'plant',
  'preview.helm.reference': 'reference',
  'preview.helm.closeHullDoors': 'closeHullDoors',
  'preview.helm.hullDoor': 'hullDoor',
  'preview.helm.ftlEngage': 'ftlEngage',
  'preview.helm.ftlSelect': 'ftlSelect',
  'preview.command.headlight': 'headlight',
  'preview.command.closeHullDoors': 'closeHullDoors',
  'preview.command.hullDoor': 'hullDoor',
  'preview.command.camera': 'camera',
  'preview.command.cameraNext': 'cameraNext',
  'preview.command.cameraBefore': 'cameraBefore',
});
/** The stations a command seat becomes. */
const CHAIR: Readonly<Partial<Record<ActionId, ChairKind>>> = Object.freeze(Object.fromEntries(CHAIR_KINDS.map((k) => [CHAIR_ACTION[k], k])));
/** The other panels' actions are named after the control itself (keys.ts panelRows). */
const PANEL_ACTION = 'preview.panel.';
const pressOf = (action: ActionId): PreviewPanelKey | undefined => (action.startsWith(PANEL_ACTION) ? (action.slice(PANEL_ACTION.length) as PreviewPanelKey) : PRESSES[action]);
/** The view's keys that go on while held (s_ViewDefaults' isStreaming, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:364-371). */
const HELD_VIEW: readonly ActionId[] = ['preview.viewAngleDown', 'preview.viewAngleUp'];
const VIEW_STEPS: Readonly<Partial<Record<ActionId, ViewStep>>> = Object.freeze({
  'preview.viewNearer': 'nearer',
  'preview.viewFarther': 'farther',
  'preview.viewAngleDown': 'angleDown',
  'preview.viewAngleUp': 'angleUp',
});
/** What one in a console's seat or at a station can't do, in both sets (a turret's gunner can, and leaves the turret by it); and with the Modern keys (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:437-458, :4540-4579). */
const NOT_SEATED: readonly ActionId[] = ['preview.sit', 'preview.prone'];
const NOT_SEATED_MODERN: readonly ActionId[] = ['preview.light', 'preview.door', 'preview.lock'];
/** A click on a panel is one whose button comes up less than this far from where it went down, in px each way (audesignerview.cpp:6117-6160). */
const CLICK_PX = 5;
/** Two taps of the key that looks round, this close in ms, bring the head level again (audesignerview.cpp:5815-5859). */
const DOUBLE_TAP_MS = 300;
/** A part this much nearer than the panel hides it from the pointer, in feet. */
const HIDES_FT = 0.1;

/** A step not answered for so long, in ms of pictures drawn meanwhile, ends the run: the ship's thread hangs. */
const STUCK_MS = 6_000;
/** The most one picture counts toward that. After a sleep or a stop of the page the answer is there and only not heard yet. */
const PICTURE_MS = 100;
/** The first pictures bring what they are made of to the card. The ship's clock waits until two follow each other this closely, in ms, and at the most for so many pictures. */
const SMOOTH_MS = 50;
const FIRST_PICTURES = 20;
/** A key of the walk that is held while the ship is made ready is held when it goes. */
const HELD_EARLY: readonly ActionId[] = ['preview.forward', 'preview.back', 'preview.left', 'preview.right', 'preview.run'];

/** How often the design is asked for again when it changed on the way: a field's edit that the key itself sent off, or Claude at work. */
const TRIES = 5;

/** The wish while the cursor is free. */
const HANDS_OFF: PreviewWish = Object.freeze({ held: 0, turn: 0, look: 0, does: [] });

/** How long after the last change of the views' distances they are saved, in ms: a held key changes them thirty times a second. */
const SAVE_VIEWS_MS = 300;

/** How often the list of the crew is asked for while it is open, in ms of pictures. */
const CREW_LIST_MS = 500;

/** The keys that are a window of orders' while one is open; all but Enter go on while held. */
const WINDOW_WALKS: readonly ActionId[] = ['preview.crewUp', 'preview.crewDown', 'preview.windowLeft', 'preview.windowRight'];
const WINDOW_KEYS: readonly ActionId[] = [...WINDOW_WALKS, 'preview.cursor'];

/** The windows by their keys. */
const WINDOW_OF: Readonly<Partial<Record<ActionId, PlayWindowId>>> = Object.freeze({ 'preview.crew': 'crew', 'preview.mission': 'mission', 'preview.units': 'units', 'preview.fight': 'fight', 'preview.tune': 'tune' });

/** The keys that scroll the list of keys while it is open. */
const SCROLLS = /^(Arrow(Up|Down)|Page(Up|Down)|Home|End|Space)$/;

/** An Esc heard this soon after the browser took the pointer for one is the same press, in ms. */
const SAME_ESC_MS = 100;
/** A module's change has so long to be made, in ms: a step that comes later is another. */
const MODULE_MS = 10_000;

/** What `preview.tune` takes: all of the volumes, and the quality the Systems tab's figures are worked out at. */
const figuresOf = (host: DocumentHost): { readonly volumes: readonly api.Allocation[]; readonly quality: number } => ({ volumes: api.allocations(host.design), quality: api.qualityOf(host.companion) });

/** Whether the ship that runs, begun with `was`, can take `now` as it flies. A design the core can't compare gets the line that says it changed. */
function onlyTuned(was: api.Design, now: api.Design): boolean {
  try {
    return op('preview.tunes', { was, now });
  } catch (e) {
    if (!(e instanceof Error && e.name === 'SohError')) throw e;
    return false;
  }
}

/** How near the view comes to a place the crew list shows, at the least, in feet. */
const SHOW_FT = 15;

/** How far ahead of the eye the view turns about when they leave onto nothing, in feet. */
const AHEAD_FT = 3;

/** The system's open dialog for another ship. */
export async function pickTarget(): Promise<PickedTarget> {
  const picked = await window.drydock.pickTargetShip();
  if (picked.ok) return { name: picked.name, bytes: picked.bytes };
  return picked.reason === 'cancelled' ? null : { refused: picked.reason };
}

/** The part of an element `requestPointerLockWithFallback` calls. */
export interface PointerLockTarget {
  requestPointerLock(options?: PointerLockOptions): unknown;
}

/** Whether unadjusted (raw) pointer movement is still requested and whether the browser refused lock. */
export interface PointerLockState {
  raw: boolean;
  refused: boolean;
}

/**
 * Requests pointer lock on `target`, preferring unadjusted movement while `state.raw` is true.
 * If `{ unadjustedMovement: true }` rejects (for any error, not only NotSupportedError — Ozone Wayland can reject
 * with SecurityError or a generic Error), retries plain `requestPointerLock()` once. Clears `state.raw = false`
 * only if the plain fallback actually succeeds, so a transient double-rejection (e.g. post-Esc cooldown) preserves
 * `state.raw` for the next click. Marks `state.refused = true` only when the plain request also rejects while
 * `stillWanted()` remains true.
 */
export function requestPointerLockWithFallback(
  target: PointerLockTarget | null | undefined,
  state: PointerLockState,
  stillWanted: () => boolean,
): void {
  if (!target) return;
  const attempt = (useRaw: boolean, fallingBack: boolean): void => {
    try {
      const p = target.requestPointerLock(useRaw ? { unadjustedMovement: true } : undefined);
      if (!(p instanceof Promise)) {
        if (fallingBack) state.raw = false;
        return;
      }
      p.then(
        () => {
          if (fallingBack) state.raw = false;
        },
        () => {
          if (!stillWanted()) return;
          if (useRaw) {
            attempt(false, true);
          } else {
            state.refused = true;
          }
        },
      );
    } catch {
      if (useRaw && stillWanted()) {
        attempt(false, true);
      }
      // no lock: it goes on without
    }
  };
  attempt(state.raw, false);
}

export class PreviewMode {
  /** 'starting' from the key until the ship can be drawn without a stop and its first picture is there (`open`); 'paused' stands still until a click or a key. */
  private state: 'off' | 'starting' | 'running' | 'paused' = 'off';
  private now: Running | null = null;
  /** What runs now, or ran last. */
  private choices = FIRST_CHOICES;
  /** Choices sent and not answered yet: only the last one's answer says where the ship is. */
  private choosing = 0;
  /** Counts the runs, so that what comes late for one that is over is let go. */
  private count = 0;
  /** When the step not yet answered was asked; null when none is out. */
  private asked: number | null = null;
  /** How long that is, in pictures' time, and when the last picture was. */
  private waited = 0;
  private pictureAt = 0;
  /** When the list of the crew was asked for last, in pictures' time. */
  private crewAsked = 0;
  /** The eye drawn last. */
  private eye: PlacedEye | null = null;
  /** The design moved on while the run was starting. */
  private changedBy: 'user' | 'claude' | null = null;
  private locked = false;
  /**
   * The user let the cursor go with a right click or Enter, and the next of either takes it back: the game's Input Mode Toggle
   * (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:298-302, :10325-10340). With the Modern keys the game's right click only takes it
   * back; here it does both with either set. The ship runs on, nothing reaches the walker (:5744), and the page's panels have the mouse.
   */
  private toggled = false;
  /** The key that frees the cursor for as long as it is held (Hand Input Mode, Temporarily, :303-310 and :650), while it is down. */
  private handKey: string | null = null;
  /** At the helm with the Modern keys: the key down that has the mouse look round and leave the ship alone, and when it went down last. */
  private lookKey: string | null = null;
  private lookTapped = -Infinity;
  /** Where the left button went down on the view with the cursor free, at a panel. */
  private pressedAt: readonly [number, number] | null = null;
  private frame = 0;
  private offs: (() => void)[] = [];
  /** The Shift keys that are down, for a pointer lost to Shift+Esc. */
  private readonly shifts = new Set<string>();
  /** Those of the crew whom the ship has flown off without. */
  private behind: ReadonlySet<number> = new Set();
  /** The keys of the walk that went down before it began, and are down still. */
  private readonly early = new Map<string, ActionId>();
  /** Whether unadjusted movement is tried and whether the browser refused the pointer (as after Esc until a click). */
  private readonly pointerLock: PointerLockState = { raw: true, refused: false };
  /** A ship's thread that is started and not yet part of the run. */
  private unowned: PreviewPort | null = null;
  /** The page round the view, out of sight while it runs. */
  private readonly whole: WholeWindow;
  /** Pressed on the bar since the last step. */
  private pressed: PreviewDoes[] = [];
  /** The volumes and the quality the running ship was given last, whether its answer is still out, and whether it refused one since the last it took. */
  private tuned = '';
  private tuning = false;
  private refusedTune = false;
  /** Who changed painted pictures since the start: the ship that runs keeps the old ones whatever comes after. */
  private paintedBy: 'user' | 'claude' | null = null;
  /** The design's steps since Play began, through each start over. */
  private steps = new PlaySteps();
  /** Tune's undos and redos, one after another. */
  private backs: Promise<void> = Promise.resolve();
  /** The last problem the rest of the page told of while the ship ran, for the status bar afterwards. */
  private problem: { readonly text: string; readonly kind: MessageKind } | null = null;
  /** Opening Tune by its key let the cursor go: closing it by the key takes it back. */
  private tuneFreed = false;
  /** When a module's change was let through: the next step that needs a new start gets one by itself, with Tune open again. */
  private moduleAt = -Infinity;
  private tuneAgain = false;
  /** The guide panel was opened for this run and goes with it. */
  private guideOpened = false;
  /** The list of keys is over the ship, which stands still for it; `goOn`: it ran before. */
  private keysOpen: { readonly goOn: boolean } | null = null;
  /** The enemy waits for the orders' answer, which says whether there can be one with a crew. */
  private enemyWaits = false;
  /** When the browser took the pointer for an Esc: that press isn't one more. */
  private escapedAt = -Infinity;
  /** The views' distances not yet saved. */
  private unsavedViews: PreviewViews | null = null;
  private saving: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private readonly d: PreviewDeps,
    private readonly start: StartPreview = START,
  ) {
    this.whole = new WholeWindow(d.element);
  }

  /** Whether Preview has the page: its keys are Preview's alone then (keyContexts `preview`), and no action runs but its own. */
  get on(): boolean {
    return this.state !== 'off';
  }

  private get free(): boolean {
    return this.toggled || this.handKey !== null;
  }

  /** Whether a held Shift is only the run's, so that the key layer leaves it out (wishes.ts). */
  get shiftRuns(): boolean {
    return this.now?.wishes.shiftRuns ?? false;
  }

  /** Has the planets' shaders built, off the page's thread, for a start that may come. They hold for the page's life; again: nothing. */
  prepare(): void {
    if (this.on) return;
    const as = firstDrawn(this.d.planets(), this.d.clouds());
    this.d.viewport.buildAhead?.((renderer, camera, world) => {
      planetPrograms(renderer, camera, world, as, true).far.catch((e: unknown) => console.error("Preview's shaders could not be built ahead", e));
    });
  }

  /** In; while it runs, again with the design as it is now, from where they stand, or aboard for one who is outside. */
  enter(): void {
    if (this.state === 'starting') return;
    // Where the body is, not the camera, which may be some feet behind it. Through their own eyes the head stays as it is tilted.
    const body = this.standing();
    if (body && this.eye && this.choices.view === 'first') {
      const at = new THREE.Vector3().setFromMatrixPosition(body.at);
      body.at.extractRotation(this.eye.at).setPosition(at);
    }
    const eye = body ?? this.eye;
    const entry = eye ? this.entryFrom(eye) : this.firstEntry();
    if (this.on) this.over(true);
    else {
      this.steps = new PlaySteps();
      this.problem = null;
    }
    this.begin(entry).catch((e: unknown) => {
      this.unowned?.end();
      this.unowned = null;
      this.failed(e);
    });
  }

  private async begin(entry: PreviewEntry): Promise<void> {
    const run = ++this.count;
    const host = this.d.host();
    this.become('starting');
    // From here the picture is the one the bytes are asked for: the answer is of the design shown now, or stale.
    this.d.holdSteps(true);
    this.changedBy = null;
    this.paintedBy = null;
    this.choices = { ...this.choices, setting: this.d.start.now.setting, body: this.d.body(), keys: this.d.keys(), views: this.unsavedViews ?? this.d.views(), starlight: starlight() };
    this.strength = this.d.hudStrength();
    this.screenOn = true;
    this.lastFrame = null;
    this.toggled = false;
    this.handKey = null;
    this.pointerLock.raw = true;
    this.pointerLock.refused = false;
    this.choosing = 0;
    this.people = [];
    this.behind = new Set();
    this.world = null;
    this.unsaid = [];
    this.pressed = [];
    this.tuned = '';
    this.tuning = false;
    this.refusedTune = false;
    this.tuneFreed = false;
    this.moduleAt = -Infinity;
    this.enemyWaits = false;
    this.whole.begin(); // while whoever has the keys still has them
    this.offs = [
      this.grab(),
      this.watchGraphics(),
      host.onChange((_e, by, _said, record) => {
        // A save's own changes in place are no change to the ship.
        if (host.inPlace) return;
        this.steps.take(record?.how ?? null);
        // Pictures being painted are kept beside the design until it is saved.
        if (record?.companion.includes('surface')) this.paintedBy = by;
        if (this.state === 'starting') this.changedBy = by;
        else this.safely(() => this.stepped(by));
      }),
    ];
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur(); // no field hears the keys
    this.takePointer(); // now, in the turn of the key that asked: the page may not later
    this.say(withKeys(TEXT.preview.starting, this.d.keymap()));
    let loaded = await host.previewLoad();
    // Stale by a step that is here by now: the picture takes it, and it is asked for again.
    for (let i = 1; i < TRIES && run === this.count && !loaded.ok && 'stale' in loaded && this.changedBy; i++) {
      this.changedBy = this.paintedBy = null;
      this.d.holdSteps(false);
      this.d.holdSteps(true);
      loaded = await host.previewLoad();
    }
    if (run !== this.count) return;
    if (!loaded.ok) return this.leave('back', 'stale' in loaded ? TEXT.preview.stale : TEXT.preview.refused(loaded.refused));
    let port: PreviewPort;
    try {
      port = this.start((m) => {
        if (run === this.count) this.safely(() => this.hear(m));
      });
    } catch (e) {
      return this.failed(e);
    }
    this.unowned = port;
    this.offs.push(pastStates.keep(host.design));
    const displayPacks = new Map<string, DisplayPackInput>();
    let displayPackEntries = this.d.modRegistry?.getCatalog().displayPacks;
    if (!displayPackEntries || displayPackEntries.length === 0) {
      const modsBridge = (window as { drydockMods?: { catalogFeatures?(): Promise<ModFeatureCatalog> } }).drydockMods;
      const cat = await modsBridge?.catalogFeatures?.().catch(() => null);
      displayPackEntries = cat?.displayPacks ?? [];
    }
    if (run !== this.count) {
      port.end();
      this.unowned = null;
      return;
    }
    for (const entry of displayPackEntries) {
      displayPacks.set(entry.id, { def: entry.pack, ...(entry.images ? { images: entry.images } : {}) });
    }
    const modsGroup = new THREE.Group();
    modsGroup.name = 'mod displays';
    this.now = {
      host,
      design: host.design,
      port,
      ship: new ShipRunning(this.d.scene, host.design),
      light: new AboardLight(this.d.scene, () => this.d.skyPlace(), () => firstDrawn(this.d.planets(), this.d.clouds()), () => this.d.planets() === 'auto'),
      hud: new Hud({ parent: this.d.element, keymap: () => this.d.keymap(), name: (id) => this.d.name(id) }),
      wishes: new Wishes(this.choices.keys),
      between: new Between(),
      world: null,
      ground: null,
      fightView: null,
      people: new People(
        {
          scene: this.d.scene,
          figure: (body, outfit) => host.figure(body, outfit),
          refused: (why) => {
            if (run === this.count) this.tell(TEXT.preview.noPeople(why));
          },
        },
        this.choices.body,
      ),
      stations: new StationsView(this.d.scene, host.design, { host: () => host }),
      seated: new SeatedHands(),
      modsGroup,
      mods: (() => {
        const partVisibility = new Map<number, boolean>();
        return new ModDisplays({
          design: host.design,
          ship: modsGroup,
          mods: () => window.drydock?.mods?.() ?? Promise.resolve({ mods: [], left: [] }),
          tagged: (design, kinds) => op('displays.tagged', { on: design, kinds }),
          taggedParts: (design, prefix) => op('preview.taggedParts', { on: design, prefix }),
          partMesh: (design, partId) => op('preview.partMesh', { on: design, partId }),
          partObject: (partId) => this.d.scene.object(partId),
          setPartVisible: (partId, visible) => {
            const obj = this.d.scene.object(partId);
            if (!obj) return;
            if (!visible) {
              if (!partVisibility.has(partId)) partVisibility.set(partId, obj.visible);
              obj.visible = false;
            } else {
              obj.visible = partVisibility.get(partId) ?? true;
              partVisibility.delete(partId);
            }
          },
          allowUntaggedMods: true,
          displayPacks,
          body: () => this.choices.body,
          figureArchetype: (speciesKey, body, outfitKind, outfitTexFile, maskFile) =>
            host.figureArchetype(speciesKey, body, outfitKind, outfitTexFile, maskFile),
          onPrompt: (prompt, modId) => {
            this.now?.hud.setNpcPrompt(prompt, modId);
          },
          onCard: (card, modId) => {
            this.now?.hud.openDialogueCard(card, modId);
          },
          onBubble: (bubble, modId) => {
            this.now?.hud.pushSpeechBubble(bubble, performance.now(), modId);
          },
          onModStopped: (modId) => {
            this.now?.hud.clearNpcUi(modId);
          },
          note: (text) => this.tell(text),
          name: (part) => this.d.name(part),
        });
      })(),
      mission: new MissionWindow({
        parent: this.d.element,
        keymap: () => this.d.keymap(),
        send: (change) => this.safely(() => this.now?.port?.post({ type: 'order', change })),
        person: (who) => {
          const p = this.people.find((x) => x.who === who);
          return p ? personName(p) : null;
        },
      }),
      units: new UnitWindow({
        parent: this.d.element,
        keymap: () => this.d.keymap(),
        name: (id) => this.d.name(id),
        send: (who, order) => this.safely(() => this.now?.port?.post({ type: 'units', who, order })),
      }),
      fight: new FightPanel({
        parent: this.d.element,
        keymap: () => this.d.keymap(),
        name: (id) => this.d.name(id),
        send: (ask) => this.safely(() => this.now?.port?.post(ask)),
        pick: () => this.pickTarget(),
      }),
      chat: new Chat({ parent: this.d.element }),
      crew: new CrewList({
        parent: this.d.element,
        keymap: () => this.d.keymap(),
        name: (id) => this.d.name(id),
        show: (place) => this.safely(() => this.show(place)),
      }),
      tune:
        this.d.sliders &&
        new TunePanel({
          parent: this.d.element,
          make: this.d.sliders,
          host: () => host,
          keymap: () => this.d.keymap(),
          startOver: (change) => {
            this.moduleAt = performance.now();
            change();
          },
          undo: () => this.back('undo'),
          redo: () => this.back('redo'),
          enemyStays: () => this.d.start.enemy !== null,
        }),
      bar: this.makeBar(),
      side: this.makeSide(host),
    };
    this.unowned = null;
    const { quality } = figuresOf(host);
    this.tuned = JSON.stringify(figuresOf(host));
    port.post({ type: 'enter', bytes: loaded.bytes, companion: loaded.companion, choices: this.choices, entry, quality });
    // Now, as its thread takes a while to be there; what it is asked for comes with the world.
    const r = this.now;
    r.ground = startGround((m) => this.safely(() => (m.type === 'tiles' ? r.world?.ground(m.ask, m.ground) : this.hear(m))));
  }

  /** What the runner says. */
  private hear(m: PreviewSays): void {
    const r = this.now;
    if (!r) return;
    switch (m.type) {
      case 'entered': {
        r.ship.begin(m.entered);
        if (r.modsGroup) this.d.scene.addToRun(r.modsGroup);
        r.mods?.begin();
        r.port?.post({ type: 'modWalk' });
        r.stations.begin();
        r.stations.hud(this.strength, this.screenOn);
        this.bringPanelFiles(r);
        r.light.begin(m.entered);
        this.bringWorld(r);
        this.bringFight(r);
        r.world?.begin();
        this.choices = { ...this.choices, setting: m.entered.frame.setting };
        r.hud.begin(m.entered, this.choices, this.d.start.now.stands === 'view');
        r.chat.begin(this.chatOn);
        if (this.changedBy) this.stepped(this.changedBy);
        this.follow(m.entered.frame);
        r.between.take(m.entered.frame, 0, performance.now());
        const { viewport } = this.d;
        if (!viewport.programs) return this.go(r);
        viewport.waits = true;
        this.open(r, viewport.programs((share) => this.now === r && this.state === 'starting' && this.say(withKeys(TEXT.preview.gettingReady(share), this.d.keymap()))));
        return;
      }
      case 'frame': {
        const at = this.asked ?? performance.now();
        if (m.to === 'step') this.asked = null;
        if (m.another) r.fightView?.another();
        if (m.poses) r.fightView?.poses(m.poses);
        this.follow(m.frame);
        if (m.slow) r.hud.slow();
        if (m.to === 'tune') {
          this.tuning = false;
          r.fight.shipTuned();
          if (this.refusedTune) {
            this.refusedTune = false;
            r.tune?.say('');
            r.hud.designChanged(onlyTuned(r.design, r.host.design) ? this.paintedBy : 'user');
          }
          this.tune(r); // what came meanwhile
        }
        // The start they got in place of the one they asked for. `frame.setting` alone won't do: it is where the ship is by now, and a ship that has flown is elsewhere.
        if (m.to === 'choose' && --this.choosing === 0 && this.choices.setting !== m.frame.setting && m.frame.said.some((s) => s.kind === 'noGround' || s.kind === 'noRoom')) {
          this.choices = { ...this.choices, setting: m.frame.setting };
          r.hud.chosen(this.choices);
        }
        // A choice's picture isn't a step on the way: the next step's is.
        if (m.to === 'step') r.between.take(m.frame, m.over, at);
        else if (m.frame.world) r.between.put(m.frame);
        return;
      }
      case 'ground':
        return r.world?.ground(m.ask, m.ground);
      case 'crew':
        this.people = m.rows;
        r.crew.take(m.rows, m.undid, m.kept);
        r.units.take(m.rows);
        r.fight.takeCrew(m.rows);
        return this.speak(r);
      case 'notTuned':
        console.warn('the running ship could not take its new volumes:', m.text);
        this.tuning = false;
        this.refusedTune = true;
        r.tune?.say(withKeys(TEXT.play.tune.notTaken, this.d.keymap()));
        r.hud.designChanged('user');
        return this.tune(r); // a step that came meanwhile may be one it can take
      case 'orders':
        r.fight.takeOrders(m.orders);
        if (this.enemyWaits) {
          this.enemyWaits = false;
          if (this.d.start.enemy) {
            this.say(TEXT.preview.fight.target.loading);
            r.fight.begin(this.d.start.enemy);
          }
        }
        r.mission.take(m.orders);
        r.units.takeRooms(m.orders.rooms);
        return;
      case 'targeted':
        this.say('');
        if (m.refused !== null && !r.fight.open) this.tell(m.refused);
        if (m.refused === null) r.fightView?.target(m.picture);
        return r.fight.targeted(m.refused, m.picture !== null, m.parts);
      case 'guns':
        return r.fight.takeGuns(m.guns);
      case 'fight':
        return r.fight.takeFight(m.fight);
      case 'estimate':
        return r.fight.takeEstimate(m);
      case 'modShip':
        r.mods?.follow(m.ship, performance.now());
        return;
      case 'modHull':
        r.mods?.hull(m.xyz);
        return;
      case 'modWalk':
        r.mods?.setWalkSnapshot({
          shipStructure: m.walk.shipStructure,
          rooms: m.walk.rooms,
          edges: m.walk.edges,
          spots: m.walk.spots,
          floors: m.walk.floors,
          floorVerts: m.walk.floorVerts,
          barriers: m.walk.barriers,
          barrierVerts: m.walk.barrierVerts,
          roomGrids: m.walk.roomGrids,
          serverActors: m.walk.serverActors,
        });
        return;
      case 'refused':
        if (m.fault) console.error('Preview stopped on a fault', m.text);
        return this.leave('back', m.fault ? TEXT.preview.failed : TEXT.preview.refused(m.text));
      case 'lost':
        console.error('Preview was lost', m.reason);
        return this.leave('back', TEXT.preview.failed);
    }
  }

  /**
   * From the ship's arrival to its first smooth pictures. No step is asked for meanwhile, so the ship's clock stands, and nobody holds a key into a picture that doesn't move. First the programs are built, off the page's thread, and
   * the ground under the ship comes; the editor's picture stays, with the line over it. Then the first pictures are drawn, which still have pictures and points to bring to the card.
   */
  private open(r: Running, programs: Promise<void>): void {
    let built = false;
    programs.then(
      () => (built = true),
      (e: unknown) => {
        console.error("Preview's shaders could not be asked for ahead", e); // each is built at its first drawing then
        built = true;
      },
    );
    let drawn = 0;
    let before = 0;
    const next = (t: number): void => {
      if (this.now !== r || this.state !== 'starting') return;
      this.safely(() => {
        if (drawn === 0 && !(built && r.world?.here !== false)) {
          r.world?.waits(t);
          return void this.bringAbout(r, t);
        }
        if (drawn > 0 && (t - before < SMOOTH_MS || drawn >= FIRST_PICTURES)) return this.go(r);
        this.d.viewport.waits = false;
        before = t;
        drawn++;
        this.picture(r, t);
      });
      if (this.now === r && this.state === 'starting') this.frame = requestAnimationFrame(next);
    };
    this.frame = requestAnimationFrame(next);
  }

  /** The ship goes, and the user has it. */
  private go(r: Running): void {
    this.d.viewport.waits = false;
    r.world?.beginPictures();
    if (this.d.viewport.programs) r.between.clear(); // its clock begins with the first step
    this.say('');
    this.become('running');
    for (const [code, action] of this.early) r.wishes.down(code, action, []);
    this.early.clear();
    if (this.d.start.enemy) {
      this.enemyWaits = true;
      r.port?.post({ type: 'orders' });
    }
    const tune = this.tuneAgain;
    this.tuneAgain = false;
    if (document.hasFocus() && document.body.dataset.shown !== 'false') {
      this.goRound();
      if (tune) this.toggleTune();
    } else this.pause();
  }

  /** What the station panels are painted with, sent to the ship's thread when it is here: nothing waits for it. */
  private bringPanelFiles(r: Running): void {
    const run = this.count;
    void panelFiles(r.host).then((files) => {
      if (files && run === this.count) this.safely(() => r.port?.post(files));
    });
  }

  /** The world round the ship, into the light's own group. */
  private bringWorld(r: Running): void {
    const { space: sky, far } = r.light;
    if (!sky || !far) return;
    r.world = new FlyingWorld({
      sky,
      far,
      planets: () => this.d.planets(),
      clouds: () => this.d.clouds(),
      design: r.host.design,
      box: this.d.scene.frameBox(),
      askGround: (of, ask) => {
        if (!of.planet) return void r.port?.post({ type: 'ground', ...ask });
        const { ask: n, eye, have, most } = ask;
        r.ground?.ask(of, { ask: n, eye, have, most });
      },
      library: (id, most) => r.host.libraryTexture(id, most),
      picture: (file) => this.gamePicture(r, file),
    });
    r.light.surround(r.world.group);
  }

  // ------------------------------------------------------------ the fight in the picture (4.6)

  /** The target, and all that is fired, in the world that was brought. */
  private bringFight(r: Running): void {
    if (!r.world) return;
    r.fightView = new FightView({ scene: this.d.scene, box: this.d.scene.frameBox(), outside: () => r.light.outside, picture: (file) => this.gamePicture(r, file), ownShield: () => r.stations.shield });
    r.stations.drawsBubble = false;
    r.light.surround(r.fightView.group);
    r.light.far?.group.add(r.fightView.far);
  }

  /** How near the far things begin with it, for the world that is drawn first. */
  private beforeFight(r: Running, eye: PlacedEye): { readonly nearest?: number } {
    const nearest = r.fightView?.look(r.between.lies, eye.at, this.lastFrame?.room == null, r.between.moment);
    return nearest === undefined ? {} : { nearest };
  }

  private drawFight(r: Running, eye: PlacedEye): void {
    if (!r.world || !r.fightView) return;
    const { moment, lies, goes } = r.between;
    this.d.viewport.setEye(eye); // for the projection of this picture
    const tall = this.d.viewport.placedCamera().projectionMatrix.elements[5]!;
    const f = this.lastFrame;
    const body = f ? new THREE.Vector3(f.body[3], f.body[7], f.body[11]) : new THREE.Vector3().setFromMatrixPosition(eye.at);
    r.fightView.draw({ moment, lies, goes, eye: eye.at, aboard: f?.parent === 'ship', body, farNear: r.world.farNear, fog: r.world.fog, sunWay: r.world.sunWay(lies), day: r.world.day, ground: this.lastFrame?.ground ?? null, high: this.d.viewport.gl?.domElement.height ?? 0, tall });
  }

  private gamePicture(r: Running, file: string): Promise<api.GamePicture | null | undefined> {
    return this.pictureFrom(r.host, file);
  }

  private async pictureFrom(host: DocumentHost, file: string): Promise<api.GamePicture | null | undefined> {
    const a = await host.interior<'gamePicture'>({ kind: 'gamePicture', file });
    return a.ok ? a.found : 'refused' in a ? null : undefined;
  }

  private askCrew(r: Running, now: number): void {
    this.crewAsked = now;
    r.port?.post({ type: 'crew' });
  }

  /** Out of Preview, onto a place the crew list names: the part that stopped them, selected, or else the spot. The view keeps its angle. */
  private show(place: CrewPlace): void {
    this.leave(place);
  }

  private follow(frame: Parameters<ShipRunning['follow']>[0]): void {
    const r = this.now;
    const sat = seatOf(r?.stations.seat);
    this.lastFrame = frame;
    this.now?.ship.follow(frame);
    this.now?.stations.follow(frame);
    // Sat down or got up, or the command seat became another station: what was held for the one is nothing to the other.
    if (r && seatOf(r.stations.seat) !== sat) {
      r.seated.clear();
      r.wishes.clear();
      this.triggers.clear();
      this.pulled = false;
      this.lookKey = null;
      this.pressedAt = null;
    }
    this.now?.light.follow(frame);
    if (r) r.mods?.setCurrentRoom(frame.room ?? '', performance.now());
    this.now?.world?.follow(frame);
    this.now?.fightView?.follow(frame);
    if (r) r.hud.lift = r.seated.lift;
    this.now?.hud.follow(frame);
    this.now?.chat.tick(frame.now);
    this.now?.people.follow(frame);
    const crew = frame.crew?.at(-1);
    if (r && crew) {
      const speed = frame.flying ? Math.hypot(...frame.flying.speed) : 0;
      this.behind = leftBehind(this.behind, crew.outside, crew.at, speed);
      r.crew.leftBehind(this.behind);
    }
    this.world = frame.world ?? this.world;
    this.now?.mission.follow(frame.world, frame.arrives);
    this.now?.bar.update(this.barState(this.now, frame));
    this.showSide();
    for (const news of this.now?.fight.follow(frame) ?? []) r?.hud.heard(withKeys(news, this.d.keymap()));
    if (r && frame.told?.length) this.hearCrew(r, frame.told);
  }

  // ------------------------------------------------------------ orders to the crew (O2)

  /** The crew as the last list had them, the world, and what was said by one whom no list here names yet. */
  private people: readonly PreviewPerson[] = [];
  private world: PreviewWorld | null = null;
  private unsaid: PreviewLine[] = [];
  /** When the mission was asked for last, in pictures' time. */
  private ordersAsked = 0;

  private get openWindow(): MissionWindow | UnitWindow | FightPanel | null {
    const r = this.now;
    return r?.mission.open ? r.mission : r?.units.open ? r.units : r?.fight.open ? r.fight : null;
  }

  /** The names come with the crew list, which is asked for when it lacks one. */
  private hearCrew(r: Running, lines: readonly PreviewLine[]): void {
    this.unsaid.push(...lines);
    if (this.unsaid.every((l) => knowsAll(l, this.people))) this.speak(r);
    else this.askCrew(r, performance.now());
  }

  private speak(r: Running): void {
    const lines = this.unsaid;
    this.unsaid = [];
    const ship = r.design.name || TEXT.preview.chat.ship;
    for (const l of lines) {
      const { who, text } = lineOf(l, this.people, this.world, ship);
      r.chat.say(who, text);
    }
  }

  private askOrders(r: Running, now: number): void {
    this.ordersAsked = now;
    r.port?.post({ type: 'orders' });
    this.askCrew(r, now);
  }

  /** Opens one of the windows, in place of whatever is open, or closes it. */
  private toggleWindow(which: PlayWindowId): void {
    const r = this.now;
    if (!r) return;
    if (which === 'tune') return this.toggleTune();
    if (which === 'crew') {
      this.closeWindows(r);
      if (r.crew.toggle()) this.askCrew(r, performance.now());
      return;
    }
    const w = r[which];
    const was = w.open;
    this.closeWindows(r);
    if (was) return;
    if (r.crew.open) r.crew.toggle();
    w.cursorFree(this.free);
    w.show();
    // The fight panel asks for its own, but for whether there can be an enemy, which the orders say.
    if (which !== 'fight') this.askOrders(r, performance.now());
    else r.port?.post({ type: 'orders' });
  }

  /** All but the crew list, which its own key turns over. */
  private closeWindows(r: Running): void {
    r.mission.end();
    r.units.end();
    r.fight.end();
    r.tune?.end();
  }

  // ------------------------------------------------------------ the bar, and Tune

  private makeBar(): PlayBar {
    const press = (does: PreviewDoes) => (): void => void this.pressed.push(does);
    return new PlayBar({
      parent: this.d.element,
      keymap: () => this.d.keymap(),
      tunes: this.d.sliders !== null,
      setting: (setting) => this.safely(() => this.to({ ...this.choices, setting }, true)),
      planets: (patch) => this.d.savePlanets(patch), // it comes back as a setting
      power: () => this.safely(() => this.to(nextChoice(this.choices, 'power'))),
      gear: press({ kind: 'gear' }),
      suitLight: press({ kind: 'light' }),
      roomLights: (brighter) => press({ kind: 'lights', brighter })(),
      window: (which) => this.safely(() => this.toggleWindow(which)),
      chat: () => this.toggleChat(),
      leave: () => this.leave('back'),
    });
  }

  // ------------------------------------------------------------ the buttons at the right edge

  /** The game has them in no view from above, and not with the screen's elements off (RenderControlButtons, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:17205-17237). */
  private showSide(): void {
    const f = this.lastFrame;
    const shows = f && this.screenOn && this.choices.view !== 'above';
    this.now?.side.show(shows ? sideEntries({ seat: f.stations.seat, prompts: f.prompts, suitLight: f.light !== null }) : [], f?.stations.seat?.kind ?? null);
  }

  private makeSide(host: DocumentHost): SideButtons {
    return new SideButtons({
      parent: this.d.element,
      keymap: () => this.d.keymap(),
      picture: (file) => this.pictureFrom(host, file),
      hears: (action) => this.reaches(action),
      press: (does) => this.safely(() => this.pressSide(does)),
    });
  }

  /** What the button's key does; the bar's wishes go the same way. */
  private pressSide(does: SideDoes): void {
    const r = this.now;
    if (!r || this.state !== 'running') return;
    if (does.kind === 'become') this.becomeStation(does.as);
    else if (does.kind === 'panel') r.seated.press('', does.key, performance.now());
    else this.pressed.push(does.does);
  }

  /** Whether a key of Preview's own does anything where they sit: some don't at a console, and more with the Modern keys. */
  private reaches(action: ActionId): boolean {
    const seat = this.now?.stations.seat;
    return !seat || seat.kind === null || !(NOT_SEATED.includes(action) || (this.choices.keys === 'modern' && NOT_SEATED_MODERN.includes(action)));
  }

  /** The command seat they sit in is to become `kind`, or a line says why it can't. */
  private becomeStation(kind: ChairKind): void {
    const r = this.now;
    const seat = r?.stations.seat;
    const place = seat?.chair.find((c) => c.kind === kind);
    if (!r || !place || seat?.kind === kind) return;
    const why = cannotText(place);
    if (why === null) r.seated.become(kind);
    else r.hud.heard(why);
  }

  /** The keys that say what a command seat shows, whatever it shows now, and before that station's own. With the Modern keys the same Alt lets the cursor go, and then the game hears none of them; here they work all the same. */
  private chairKey(e: KeyboardEvent): boolean {
    if (this.state !== 'running' || !this.now?.stations.seat?.chair.length) return false;
    const action = actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['command'], this.d.keymap());
    const kind = action === null ? undefined : CHAIR[action];
    if (!kind) return false;
    if (!e.repeat) this.safely(() => this.becomeStation(kind));
    return true;
  }

  private barState(r: Running, f: PreviewFrame): BarState {
    const lights = f.prompts.find((p) => p.kind === 'lights');
    const open = r.crew.open ? 'crew' : r.mission.open ? 'mission' : r.units.open ? 'units' : r.fight.open ? 'fight' : r.tune?.open ? 'tune' : null;
    return { setting: f.setting, planets: this.d.planets(), clouds: this.d.clouds(), power: f.power, powerOn: this.choices.powerOn, gearDown: f.gearDown, brighter: lights?.brighter ?? false, darker: lights?.darker ?? false, suitLight: f.light !== null, chat: r.chat.shown, open, seated: f.stations.seat?.kind ?? null };
  }

  /** The setting or the power as `choices` has it, by a key or on the bar. `start`: the setting was chosen, for the next time too. */
  private to(choices: PreviewMode['choices'], start = false): void {
    const r = this.now;
    if (!r) return;
    this.choices = choices;
    if (start) this.d.start.set({ setting: choices.setting });
    r.hud.chosen(this.choices);
    this.choose(r, start);
  }

  /** Its key opens Tune and lets the cursor go for it, as sliders are for a cursor; again, both are as before. */
  private toggleTune(): void {
    const r = this.now;
    if (!r?.tune) return;
    if (r.tune.open) {
      r.tune.end();
      if (this.tuneFreed && this.toggled) this.toggleCursor();
      this.tuneFreed = false;
      return;
    }
    this.closeWindows(r);
    if (r.crew.open) r.crew.toggle();
    this.tuneFreed = !this.toggled;
    if (!this.toggled) this.loosen(() => (this.toggled = true));
    r.tune.cursorFree(this.free);
    r.tune.show();
  }

  /** Undo or redo from Tune: the step in the document, which the running ship takes as any other. Only steps made since Play began: older ones would go unseen. */
  private back(which: 'undo' | 'redo'): void {
    const r = this.now;
    if (!r) return;
    const t = TEXT.play.tune;
    const go = async (): Promise<void> => {
      if (this.now !== r) return;
      await r.tune?.beforeUndo();
      if (this.now !== r) return;
      if (!this.steps.can(which)) return r.tune?.say(which === 'undo' ? t.noUndo : t.noRedo);
      await r.host[which]();
    };
    // Each is asked once the one before is done, or a second press would count that one's step still.
    this.backs = this.backs.then(go).catch((e: unknown) => this.now?.tune?.say(e instanceof Error ? e.message : String(e)));
  }

  /** The design went on by a step while the ship runs. What only changes volumes or the quality goes into the ship as it is; all else needs a new start, and the screen says so. */
  private stepped(by: 'user' | 'claude'): void {
    const r = this.now;
    if (!r) return;
    r.tune?.stepped();
    if (onlyTuned(r.design, r.host.design)) {
      r.hud.designChanged(this.paintedBy); // an undo may have brought the ship back that runs
      return this.tune(r);
    }
    const asked = this.moduleAt;
    this.moduleAt = -Infinity;
    if (by === 'user' && performance.now() - asked < MODULE_MS) {
      this.tuneAgain = true;
      return this.enter();
    }
    r.hud.designChanged(by);
  }

  /** The volumes and the quality as they are now go to the ship, one change at a time: a slider moves faster than a large ship is worked out. */
  private tune(r: Running): void {
    if (this.tuning) return;
    const now = figuresOf(r.host);
    const what = JSON.stringify(now);
    if (what === this.tuned) return;
    this.tuned = what;
    this.tuning = true;
    r.port?.post({ type: 'tune', ...now });
  }

  /** What stands in the status bar else, which is out of sight: over the view, until it is taken off by ''. */
  private say(text: string, kind?: MessageKind): void {
    this.whole.say(text);
    this.d.status(text, kind);
  }

  /** One line among what just happened, which goes by itself. */
  tell(text: string): void {
    this.safely(() => this.now?.hud.heard(text));
  }

  /** What the rest of the page says while the ship runs (a save that failed): the status bar is out of sight, so a problem is said over the view, and in the bar afterwards. */
  saidElsewhere(text: string, kind: MessageKind = 'plain'): void {
    if (!this.on || text === '' || (kind !== 'problem' && kind !== 'warning')) return;
    this.problem = { text, kind };
    this.tell(text);
  }

  /** Another save has begun: the last one's problem is out of date. */
  problemOver(): void {
    this.problem = null;
  }

  /**
   * The graphics card started over: three makes its things anew from what the page holds, but the target's numbers are let go once they are on the card
   * (other-ship.ts), and the stars are on the card alone (sky.ts). So the run ends, and the next has both again.
   */
  private watchGraphics(): () => void {
    const canvas = this.canvas;
    const back = (): void => this.leave('back', TEXT.preview.graphicsLost);
    canvas?.addEventListener('webglcontextrestored', back);
    return () => canvas?.removeEventListener('webglcontextrestored', back);
  }

  /** The guide panel beside the running ship, or away again. */
  callGuide(): void {
    const g = this.d.guide();
    if (!g || !this.on) return;
    if (this.whole.guided && g.shown()) {
      this.whole.guide(false);
      if (this.guideOpened) g.toggle();
      this.guideOpened = false;
      return;
    }
    if (!g.shown()) {
      g.toggle();
      this.guideOpened = true;
    }
    this.whole.guide(true);
    if (!this.toggled) this.loosen(() => (this.toggled = true));
  }

  /** The list of keys over the ship, which stands still meanwhile as with any loss of the keys; again, it is gone and the ship has them back. */
  callKeys(): void {
    if (this.keysOpen) return this.closeKeys();
    if (this.state !== 'running' && this.state !== 'paused') return;
    this.keysOpen = { goOn: this.state === 'running' };
    this.pause();
    this.whole.keys(true);
    this.d.keyList(true);
  }

  private closeKeys(): void {
    const was = this.keysOpen;
    if (!was) return;
    this.keysOpen = null;
    this.whole.keys(false);
    this.d.keyList(false);
    if (was.goOn) this.goOn();
  }

  /** A key with the list open: its own and Esc close it, those that scroll are the list's, and nothing else is anybody's. */
  private listKey(e: KeyboardEvent, own: boolean): void {
    if (SCROLLS.test(e.code)) return;
    e.preventDefault();
    if (!e.repeat && (own || e.code === 'Escape')) this.closeKeys();
  }

  // ------------------------------------------------------------ the fight: the panel's file, and a turret's trigger

  /** The keys and the mouse button that hold the trigger down, and whether one went down since the last step: a short pull counts. */
  private readonly triggers = new Set<string>();
  private pulled = false;

  /** A turret is the one seat with no panel of its own (its kind is null). */
  private get atTurret(): boolean {
    const seat = this.now?.stations.seat;
    return !!seat && seat.kind === null;
  }

  private pull(code: string): void {
    if (this.state !== 'running' || this.free || !this.atTurret) return;
    this.triggers.add(code);
    this.pulled = true;
  }

  private takeTrigger(): boolean {
    const fire = this.pulled || this.triggers.size > 0;
    this.pulled = false;
    return fire;
  }

  /** The system's open dialog for the target's design. It takes the keys and the pointer, so the ship stands still until they go on. */
  private async pickTarget(): Promise<PickedTarget> {
    const run = this.count;
    this.pause();
    const picked = await pickTarget();
    return run === this.count ? picked : null;
  }

  /** A window of orders, the crew list or Tune is over the view. */
  private get covered(): boolean {
    return this.openWindow !== null || this.now?.crew.open === true || this.now?.tune?.open === true;
  }

  /** Esc: a step back inside the window, else it closes; so does the crew list. */
  private closeStep(): void {
    const w = this.openWindow;
    if (w) {
      if (!w.back()) w.end();
    } else if (this.now?.crew.open) this.now.crew.toggle();
    else this.now?.tune?.end();
  }

  private windowKey(action: ActionId): void {
    const w = this.openWindow;
    if (!w) return;
    if (action === 'preview.crewUp') w.up();
    else if (action === 'preview.crewDown') w.down();
    else if (action === 'preview.windowLeft') w.left();
    else if (action === 'preview.windowRight') w.right();
    else w.enter();
  }

  /** A picture: the next step is asked for unless one is still out, and the eye goes between the ticks there are. */
  private goRound(): void {
    // `t` is the picture's own time, which comes evenly; the clock read in here shakes with whatever the page did before it.
    const draw = (t: number): void => {
      const r = this.now;
      if (this.state !== 'running' || !r) return;
      this.safely(() => {
        if (document.querySelector('dialog:modal') !== null) return this.pause(); // a question to the user has the pointer
        if (this.d.keys() !== this.choices.keys) this.useKeys(this.d.keys());
        if (this.d.body() !== this.choices.body) this.useBody(r, this.d.body());
        if (this.asked === null) {
          this.lightOfStars(r);
          if (this.now !== r) return; // refused
          this.asked = performance.now();
          this.waited = 0;
          const wish = this.free ? { ...HANDS_OFF, does: this.pressed.splice(0) } : r.wishes.take();
          const fire = this.takeTrigger();
          r.port?.post({ type: 'step', wish: r.stations.seat ? { ...wish, hands: { ...r.seated.take(performance.now()), fire } } : wish }); // in the page the answer is here already
        } else if (!r.fight.busy && this.choosing === 0 && !this.tuning && (this.waited += Math.min(PICTURE_MS, Math.max(0, t - this.pictureAt))) > STUCK_MS) {
          console.error('Preview gave no answer to a step');
          return this.leave('back', TEXT.preview.stuck);
        }
        this.pictureAt = t;
        if (this.now !== r) return; // and it may have been a refusal
        if (r.crew.open && t - this.crewAsked >= CREW_LIST_MS) this.askCrew(r, t);
        if ((r.mission.open || r.units.open) && t - this.ordersAsked >= CREW_LIST_MS) this.askOrders(r, t);
        if (r.fight.open) r.fight.tick(t);
        this.picture(r, t);
      });
      if (this.now === r && this.state === 'running') this.frame = requestAnimationFrame(draw);
    };
    this.frame = requestAnimationFrame(draw);
  }

  /** One picture of the ship as it is by now. */
  private picture(r: Running, t: number): void {
    const eye = this.bringAbout(r, t);
    if (eye) this.drawFight(r, eye);
    this.d.viewport.setEye(this.eye);
    r.stations.draw(this.d.viewport.placedCamera(), this.d.viewport.gl?.domElement.height ?? 0);
    if (r.mods) {
      const nowMs = performance.now();
      if (r.mods.wantsHull()) r.port?.post({ type: 'modHull' });
      if (r.mods.wants(nowMs)) r.port?.post({ type: 'modShip' });
      const cam = this.d.viewport.placedCamera();
      if (this.lastFrame) {
        const cm = cam.matrixWorld.elements;
        const pos: api.Vec3 = [this.lastFrame.body[3]!, this.lastFrame.body[7]!, this.lastFrame.body[11]!];
        r.mods.setPlayerView({
          parentKind: this.lastFrame.parent === 'ship' ? 1 : 3,
          parentHandle: this.lastFrame.parent === 'ship' ? 1 : 0,
          pos,
          eye: [cm[12]!, cm[13]!, cm[14]!],
          look: [-cm[8]!, -cm[9]!, -cm[10]!],
          roomName: this.lastFrame.room ?? '',
          flags: this.lastFrame.stations.seat !== null ? 1 : 0,
        });
      }
      r.mods.draw(cam, this.d.viewport.gl?.domElement.height ?? 0, nowMs);
      const actorPos = r.mods.actors.getActorPositions();
      const [cssW, cssH] = this.d.viewport.cssSize;
      r.hud.drawSpeechBubbles(cam, cssW, cssH, actorPos, nowMs);
      if (this.lastFrame) {
        const dismissed = r.hud.checkDialogueRange([this.lastFrame.body[3]!, this.lastFrame.body[7]!, this.lastFrame.body[11]!], actorPos);
        if (dismissed !== null) r.mods.uiEvent(28, dismissed.actorId, 0, dismissed.ownerMod);
      }
    }
    r.hud.locate(this.circleAt(), this.d.viewport.cssSize[1]);
    r.hud.overView(this.openWindow !== null, this.pointerLock.refused && !this.locked && !this.free);
    this.d.viewport.render();
  }

  /** The crew and the world as the next picture has them; the world asks for its ground here. The eye of that picture, or null right after a pause: all stands as it was drawn. */
  private bringAbout(r: Running, t: number): PlacedEye | null {
    const eye = r.between.at(t);
    this.eye = eye ?? this.eye;
    if (!eye) return null;
    const { lies, goes, moment } = r.between;
    r.people.draw(moment, lies);
    const [wide, high] = this.d.viewport.cssSize;
    const nothing = r.world?.draw({ at: t, moment, lies, goes, eye: eye.at, aspect: high > 0 ? wide / high : 1, above: this.choices.view === 'above', body: this.lastFrame && new THREE.Vector3(this.lastFrame.body[3], this.lastFrame.body[7], this.lastFrame.body[11]), ...this.beforeFight(r, eye) });
    if (nothing) r.light.shown(r.world?.sunWay(lies) ?? null, nothing);
    return eye;
  }

  // ------------------------------------------------------------ standing still

  /** The window or the tab was left, or a question came up: the ship stands still, every key is let go, and the pointer is free. */
  private pause(): void {
    const r = this.now;
    if (this.state !== 'running' || !r) return;
    this.become('paused');
    this.toggled = false;
    this.handKey = null;
    cancelAnimationFrame(this.frame);
    this.shifts.clear();
    this.freePointer();
    this.safely(() => {
      r.port?.post({ type: 'pause' });
      r.wishes.clear();
      r.seated.clear();
      this.triggers.clear();
      this.pulled = false;
      this.lookKey = null;
      this.pressedAt = null;
      this.tellFree(r);
      r.hud.paused(true);
    });
  }

  /** Whether the cursor is free, to all that stands over the view. */
  private tellFree(r: Running): void {
    r.hud.cursorFree(this.toggled ? 'toggled' : this.handKey !== null ? 'held' : null);
    for (const w of [r.crew, r.chat, r.mission, r.units, r.fight, r.tune]) w?.cursorFree(this.free);
    r.bar.show(this.free);
    r.side.cursorFree(this.free);
  }

  private goOn(): void {
    const r = this.now;
    if (this.state !== 'paused' || !r) return;
    this.takePointer();
    this.become('running');
    this.safely(() => {
      r.between.clear();
      r.hud.paused(false);
      this.goRound();
    });
  }

  /** The tab is shown or hidden: hidden, the ship stands still until they come back and go on. */
  shown(on: boolean): void {
    if (!on) this.pause();
  }

  // ------------------------------------------------------------ keys and pointer

  /** A key pressed while Preview has the page; `action` as its own key layer reads it. */
  keyDown(e: KeyboardEvent, action: ActionId | null): void {
    this.now?.mods?.resumeAudio();
    if (e.code.startsWith('Shift')) this.shifts.add(e.code);
    if (e.altKey && e.code === 'F4') return; // closes the window, as that press does unhindered
    const list = actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['window'], this.d.keymap()) === 'help.keys';
    if (this.keysOpen) return this.listKey(e, list);
    if (list) {
      e.preventDefault();
      return e.repeat ? undefined : this.callKeys();
    }
    if (this.free && this.now?.tune?.key(e)) return e.preventDefault();
    if (this.free && inField(e) && !/^F\d+$/.test(e.code)) {
      // A panel's field, with the cursor free. Esc leaves the field, and the next one is Play's.
      if (e.code === 'Escape' && document.activeElement instanceof HTMLElement) document.activeElement.blur();
      return;
    }
    if (this.free && controlTakes(e)) return;
    e.preventDefault();
    if (this.free && e.code === 'Tab' && !e.repeat) return this.now?.bar.focus();
    if (this.free && this.now?.tune?.open && !e.repeat) {
      const step = actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['window'], this.d.keymap());
      if (step === 'edit.undo' || step === 'edit.redo') return this.back(step === 'edit.undo' ? 'undo' : 'redo');
    }
    if (this.state === 'running' && this.now?.hud.dialogueCardOpen && !e.repeat) {
      const choice = digitOf(e.code);
      if (choice !== null && choice >= 1 && choice <= 4) {
        if (choice <= this.now.hud.dialogueCardChoiceCount) {
          e.preventDefault();
          const actorId = this.now.hud.dialogueCardActorId;
          const ownerMod = this.now.hud.dialogueCardOwnerMod;
          this.now.hud.closeDialogueCard();
          this.now.mods?.uiEvent(28, actorId, choice, ownerMod);
          return;
        }
        return;
      }
    }
    if (this.state === 'running' && !this.free && this.now?.hud.hasVisibleNpcPrompt && !e.repeat) {
      const isFallback = !ctrlHeld(e) && !e.altKey && !e.metaKey && isPreviewNpcFallbackKey(e.code);
      if (action === 'preview.use' || isFallback) {
        e.preventDefault();
        const actorId = this.now.hud.activeNpcPrompt?.actorId ?? 0;
        const ownerMod = this.now.hud.npcPromptOwnerMod;
        this.now.mods?.uiEvent(27, actorId, 0, ownerMod);
        return;
      }
    }
    if (this.chairKey(e)) return;
    if (action !== null) action = overWindow(action, e.code, this.covered);
    // Up and Down are the crew list's while it is open, and held they go on through it; closed, they are the run's like any other key.
    const steps = this.now?.crew.open === true && (action === 'preview.crewUp' || action === 'preview.crewDown');
    const walks = steps || (this.openWindow !== null && action !== null && WINDOW_WALKS.includes(action));
    if (e.repeat && !walks && !(action !== null && HELD_VIEW.includes(action))) return;
    // A key of the station's alone, which Preview's own layer doesn't have.
    if (action === null) {
      if (this.state === 'running') this.seatKey(e);
      return;
    }
    // Esc goes back a step at a time; the key that started Preview leaves it all the same.
    if (action === 'preview.leave' && e.code === 'Escape') return this.escape();
    if (action === 'preview.leave') return this.leave('back');
    if (this.state === 'starting') return HELD_EARLY.includes(action) ? void this.early.set(e.code, action) : undefined;
    if (action === 'preview.leaveHere') return this.leave('here');
    if (action === 'preview.again') return this.enter();
    if (this.state === 'paused') return this.goOn();
    // An open window's arrows and Enter are its own, before the station's: closed, they fly the ship.
    if (this.openWindow && WINDOW_KEYS.includes(action)) return this.safely(() => this.windowKey(action));
    // The crew list's Up and Down stay the list's while it is open.
    if (!steps && this.seatKey(e)) return;
    // Before the key that frees the cursor for a moment: Classic's is Ctrl, which is half of the angle's keys.
    if (this.viewKey(action)) return;
    if (!this.reaches(action)) return;
    const which = WINDOW_OF[action];
    if (which) return this.safely(() => this.toggleWindow(which));
    if (action === 'preview.fire') return this.safely(() => this.pull(e.code));
    if (steps) return this.safely(() => this.now?.crew.move(action === 'preview.crewUp' ? -1 : 1));
    // With the list open this key shows the chosen person's place; with the cursor let go by it, it takes the cursor back as ever.
    if (action === 'preview.cursor' && !this.toggled && this.now?.crew.open) return this.safely(() => this.now?.crew.showPicked());
    if (action === 'preview.cursor') return this.toggleCursor();
    if (action === 'preview.hand') return this.handKey === null ? this.loosen(() => (this.handKey = e.code)) : undefined;
    // With that key held no other is a choice, but those of the walk are heard: what is still down as it goes up goes on.
    if (this.handKey !== null) return this.safely(() => this.now?.wishes.down(e.code, action, []));
    if (action === 'preview.keys') return this.d.saveKeys(this.choices.keys === 'classic' ? 'modern' : 'classic'); // it comes back as a setting (goRound)
    if (action === 'preview.body') {
      if (!this.d.hasCharacter()) return this.safely(() => this.now?.hud.noCharacter());
      return this.d.saveBody(this.choices.body === null ? 'mine' : 'default'); // so does this
    }
    const choice = action === 'preview.setting' ? 'setting' : action === 'preview.power' ? 'power' : null;
    this.safely(() => {
      const r = this.now;
      if (!r) return;
      if (choice === null) return this.free ? undefined : r.wishes.down(e.code, action, r.hud.prompts);
      if (choice === 'setting') {
        // On from where the ship is now, which may have flown there.
        const from = this.choosing === 0 ? (this.lastFrame?.setting ?? this.choices.setting) : this.choices.setting;
        return this.to(nextChoice({ ...this.choices, setting: from }, 'setting'), true);
      }
      // With its plant running the switch would turn over unseen, and be on when the plant stops.
      if (this.lastFrame?.power && !this.choices.powerOn) return r.hud.heard(TEXT.play.bar.plantRuns);
      this.to(nextChoice(this.choices, 'power'));
    });
  }

  /** Esc as a key: closes an open dialogue card first, then frees the mouse, closes what is open, or leaves. */
  private escape(): void {
    if (performance.now() - this.escapedAt < SAME_ESC_MS) return;
    if (this.now?.hud.dialogueCardOpen) {
      const actorId = this.now.hud.dialogueCardActorId;
      const ownerMod = this.now.hud.dialogueCardOwnerMod;
      this.now.hud.closeDialogueCard();
      this.now.mods?.uiEvent(28, actorId, 0, ownerMod);
      return;
    }
    const menu = this.now?.bar.menuOpen ?? false;
    switch (escape(this.free || this.state !== 'running', menu, this.covered)) {
      case 'free':
        return this.loosen(() => (this.toggled = true));
      case 'closeMenu':
        return void this.now?.bar.closeMenu();
      case 'closeWindow':
        return this.safely(() => this.closeStep());
      case 'leave':
        return this.leave('back');
    }
  }

  // ------------------------------------------------------------ the views and the screen (F4)

  /** The last one on foot, which the view from above goes back to. */
  private person: PersonView = 'first';
  private strength = 5;
  private screenOn = true;
  /** The chat of the crew is on; kept from one run to the next. */
  private chatOn = true;
  private lastFrame: PreviewFrame | null = null;

  /** A key of the views, of the head-up display or of the screen; whether `action` was one. They work with the cursor free too. */
  private viewKey(action: ActionId): boolean {
    const step = VIEW_STEPS[action];
    const what = action === 'preview.view' ? 'view' : action === 'preview.above' ? 'above' : null;
    const dim = action === 'preview.hudDimmer' ? -1 : action === 'preview.hudBrighter' ? 1 : 0;
    if (action === 'preview.chat') return this.toggleChat(), true;
    if (!step && !what && !dim && action !== 'preview.screen') return false;
    this.safely(() => {
      const r = this.now;
      if (!r) return;
      if (what) {
        this.choices = nextChoice(this.choices, what, this.person);
        if (this.choices.view !== 'above') this.person = this.choices.view;
        r.hud.chosen(this.choices);
        this.choose(r);
      } else if (step) {
        const was = this.choices.views ?? PREVIEW_VIEWS;
        const views = viewsAfter(was, this.choices.view, step);
        if (views.every((x, i) => x === was[i])) return;
        this.choices = { ...this.choices, views };
        this.saveViewsSoon(views);
        this.choose(r);
      } else if (dim) {
        const strength = Math.min(10, Math.max(0, this.strength + dim));
        if (strength === this.strength) return;
        this.strength = strength;
        this.d.saveHudStrength(strength);
        r.stations.hud(strength, this.screenOn);
      } else {
        this.screenOn = !this.screenOn;
        r.stations.hud(this.strength, this.screenOn);
        r.hud.screen(this.screenOn);
        r.chat.screen(this.screenOn);
        this.showSide();
        this.say(this.screenOn ? '' : withKeys(TEXT.preview.screenOff, this.d.keymap()));
      }
    });
    return true;
  }

  private toggleChat(): void {
    this.safely(() => {
      const r = this.now;
      if (!r) return;
      this.chatOn = r.chat.toggle();
      r.hud.heard(withKeys(this.chatOn ? TEXT.preview.chat.on : TEXT.preview.chat.off, this.d.keymap()));
    });
  }

  /** Where the one looked down on is seen, as shares of the view's width and height from its top left; null in another view. The body and the eye are of one frame, so the place doesn't shake between ticks. */
  private circleAt(): readonly [number, number] | null {
    const f = this.lastFrame;
    if (!f || this.choices.view !== 'above') return null;
    const seen = new THREE.Vector3(f.body[3]!, f.body[7]!, f.body[11]!).applyMatrix4(threeOf(f.camera).invert());
    if (seen.z >= 0) return null;
    seen.applyMatrix4(this.d.viewport.placedCamera().projectionMatrix);
    return [(seen.x + 1) / 2, (1 - seen.y) / 2];
  }

  /**
   * How far up the head is tilted, in radians. From above the eye looks down whatever the head does, so it is the top of the picture that tilts
   * with the head (rust: camera.rs).
   */
  private headTilt(r: Running): number {
    const f = this.lastFrame;
    if (!f || this.choices.view !== 'above') return r.stations.tilt;
    const [c, b] = [f.camera, f.body];
    return Math.asin(Math.max(-1, Math.min(1, c[1]! * b[2]! + c[5]! * b[6]! + c[9]! * b[10]!)));
  }

  /** The eyes of the body, level, the way it faces, in any view: for starting over, and for leaving from above. null before the first picture. */
  private standing(): PlacedEye | null {
    const f = this.lastFrame;
    return f && this.eye ? eyesOf(f.body, this.eye.near) : null;
  }

  private saveViewsSoon(views: PreviewViews): void {
    this.unsavedViews = views;
    clearTimeout(this.saving);
    this.saving = setTimeout(() => this.saveViewsNow(), SAVE_VIEWS_MS);
  }

  private saveViewsNow(): void {
    clearTimeout(this.saving);
    const views = this.unsavedViews;
    this.unsavedViews = null;
    if (views) this.d.saveViews(views);
  }

  /**
   * The key as the station before them has it, at the helm or a command seat; whether it was the station's, and so nothing else's. With the cursor free it
   * reaches neither (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:5744).
   */
  private seatKey(e: KeyboardEvent): boolean {
    const r = this.now;
    const kind = r?.stations.seat?.kind;
    const context = STATION_CONTEXTS.find((c) => c === kind);
    if (!r || !context) return false;
    const press = { code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey };
    const action = actionFor(press, [context], this.d.keymap());
    if (action === null) return false;
    if (this.free) return true;
    this.safely(() => {
      const steer = STEERS[action];
      const key = pressOf(action);
      if (steer !== undefined) r.seated.down(e.code, steer);
      else if (key !== undefined) {
        const now = performance.now();
        r.seated.press(e.code, key, now);
        for (const also of this.sharing(context, action, press)) r.seated.press(`${e.code} ${also}`, also, now);
      }
      else if (action === 'preview.helm.getUp') r.wishes.down(e.code, 'preview.use', []);
      else if (action === 'preview.helm.lookRound') {
        this.lookKey = e.code;
        const now = performance.now();
        if (now - this.lookTapped < DOUBLE_TAP_MS) r.wishes.tilt(-this.headTilt(r));
        this.lookTapped = now;
      }
    });
    return true;
  }

  /**
   * The other controls of the panel on the same press, which it works too, as the game does: Classic's Q decontaminates and gives physical therapy
   * (dpstationsurgery.cpp:40, :52). Not the helm's, whose keys answer with any modifier held.
   */
  private sharing(context: KeyContext, first: ActionId, press: { code: string; ctrl: boolean; shift: boolean; alt: boolean }): PreviewPanelKey[] {
    if (context === 'helm') return [];
    const rows = this.d.keymap().filter((b) => b.context === context && b.chords.some((c) => c.code === press.code && !!c.ctrl === press.ctrl && !!c.shift === press.shift && !!c.alt === press.alt));
    // A key of the user's own takes it from the game's.
    const own = rows.some((b) => b.usersOwn);
    return rows.filter((b) => b.action !== first && !!b.usersOwn === own).flatMap((b) => pressOf(b.action) ?? []);
  }

  /** `again`: a setting was chosen, and the ship goes to that start wherever it has flown. */
  private choose(r: Running, again = false): void {
    this.choosing++;
    r.port?.post({ type: 'choose', choices: this.choices, again });
  }

  /** The sky is made some seconds after space is first shown, and with it comes how much light its stars give. */
  private lightOfStars(r: Running): void {
    const now = starlight();
    if (now === this.choices.starlight) return;
    this.choices = { ...this.choices, starlight: now };
    this.choose(r);
  }

  keyUp(e: KeyboardEvent): void {
    this.shifts.delete(e.code);
    this.early.delete(e.code);
    if (e.key === 'Alt') e.preventDefault(); // or the window's menu takes the keys
    this.triggers.delete(e.code);
    if (this.state !== 'running') return;
    this.safely(() => this.now?.wishes.up(e.code));
    this.safely(() => this.now?.seated.up(e.code, performance.now()));
    if (e.code === this.lookKey) this.lookKey = null;
    if (e.code === this.handKey) this.loosen(() => (this.handKey = null));
  }

  /** The other body, chosen here or in the Preferences. */
  private useBody(r: Running, body: PreviewBody): void {
    this.choices = { ...this.choices, body };
    r.people.wear(body);
    r.hud.chosen(this.choices);
    this.choose(r);
  }

  /** The other set of keys, chosen here or in the Preferences. */
  private useKeys(keys: KeySet): void {
    const r = this.now;
    if (!r) return;
    this.choices = { ...this.choices, keys };
    r.wishes.use(keys);
    r.seated.clear();
    this.lookKey = null;
    this.choosing++;
    r.hud.chosen(this.choices);
    r.port?.post({ type: 'choose', choices: this.choices });
  }

  /** Lets the cursor go or takes it back, on a right click or its key. */
  private toggleCursor(): void {
    // A key that stays down goes on once the cursor is taken back, as after the key that frees it for a moment.
    this.loosen(() => (this.toggled = !this.toggled));
  }

  /** Does `change` to what holds the cursor free, and what comes of it: the pointer goes or comes back. */
  private loosen(change: () => void): void {
    const r = this.now;
    if (this.state !== 'running' || !r) return;
    const was = this.free;
    change();
    this.safely(() => this.tellFree(r));
    if (this.free === was) return;
    this.safely(() => r.wishes.rest());
    this.pressed = [];
    this.pressedAt = null;
    if (this.free) {
      // What was held at the station lapses: no key reaches it now.
      r.seated.clear();
      this.triggers.clear();
      this.pulled = false;
      this.lookKey = null;
      return this.freePointer();
    }
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur(); // the keys are the walk's again
    this.takePointer();
  }

  /**
   * The mouse looks, a press goes on after a pause, a right click frees the cursor, the middle button is the suit's light, and nothing else of the pointer reaches the page; a dialog keeps
   * its own, and with the cursor free so does all that isn't the view.
   */
  private grab(): () => void {
    // A button that was down before Preview began (a panel's edge being dragged) goes up for whoever waits for it.
    const pressed = new Set<number>();
    const eat = (e: Event): boolean => {
      if (e.target instanceof Element && e.target.closest('dialog') !== null) return false;
      if (this.keysOpen && e.target instanceof Element && e.target.closest('#keys') !== null) return false;
      // A panel's own drag goes on over the view.
      if (this.free && (e.target !== this.canvas || (e instanceof MouseEvent && e.type.endsWith('move') && e.buttons !== 0 && pressed.size === 0))) return false;
      e.preventDefault();
      e.stopImmediatePropagation();
      return true;
    };
    const only = Object.fromEntries(['pointermove', 'click', 'dblclick', 'auxclick', 'contextmenu', 'mousedown', 'mouseup'].map((t) => [t, (e: Event) => void eat(e)]));
    const off = grabWindow({
      ...only,
      pointerup: (e) => {
        const { button } = e as PointerEvent;
        if (!pressed.delete(button)) return;
        if (button === 0) this.triggers.delete('Mouse0');
        if (eat(e) && button === 0) this.safely(() => this.clickPanel(e as PointerEvent));
      },
      pointerdown: (e) => {
        if (!eat(e)) return;
        this.now?.mods?.resumeAudio();
        const { button } = e as PointerEvent;
        pressed.add(button);
        if (this.keysOpen) this.closeKeys();
        else if (this.state === 'paused') this.goOn();
        else if (button === 2) this.toggleCursor();
        else if (this.free) {
          // A left click works the panel of one who sits; else it does nothing here: the game's hand is no part of Preview.
          this.now?.bar.closeMenu();
          const { clientX, clientY } = e as PointerEvent;
          if (button === 0) this.pressedAt = [clientX, clientY];
        }
        else {
          // One refused before is asked for again. The click that the screen asked for takes the pointer and fires nothing.
          const asked = this.pointerLock.refused && !this.locked;
          this.pointerLock.refused = false;
          if (!this.locked) this.takePointer();
          // The left button is a turret's trigger (CI_FireItem, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:209-212, :387-389).
          if (button === 0 && !asked) this.safely(() => this.pull('Mouse0'));
          // The middle button uses the item in hand in both sets, as its key does (CI_UseItem, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:197-201): here the suit's light.
          if (button === 1 && this.state === 'running') this.safely(() => this.now?.wishes.down('Mouse1', 'preview.light', []));
        }
      },
      mousemove: (e) => {
        if (!eat(e) || this.state !== 'running' || this.free) return;
        const { movementX, movementY } = e as MouseEvent;
        this.safely(() => {
          const r = this.now;
          if (!r) return;
          // At the helm with the Modern keys the mouse is the stick, unless they look round (audesignerview.cpp:5857-5894).
          if (r.stations.seat?.kind === 'helm' && this.choices.keys === 'modern' && this.lookKey === null) r.seated.fly(movementX, movementY);
          else r.wishes.look(movementX, movementY);
        });
      },
      blur: (e) => {
        if (e.target === window) this.pause(); // a field's own comes through here too
      },
    });
    // Not passive, or the browser wouldn't let the wheel be stopped.
    const wheel = (e: Event): void => void eat(e);
    window.addEventListener('wheel', wheel, { capture: true, passive: false });
    const lock = (): void => {
      const now = document.pointerLockElement === this.canvas && this.canvas !== null;
      const was = this.locked;
      this.locked = now;
      if (now) this.pointerLock.refused = false;
      if (now && this.free) return this.freePointer(); // asked for before they let it go
      if (!was || now) return;
      // The browser took it: by Esc, whose key press then never comes, or because the window was left.
      // With Shift down it hides the screen, and the pointer is asked for again, now or at the next click.
      const what = lockLost(document.hasFocus(), this.shifts.size > 0);
      if (what === 'pause') return this.pause();
      if (this.state === 'starting' && what === 'free') return this.leave('back'); // the ship isn't there yet, and Esc calls it off
      if (what === 'screen') {
        this.viewKey('preview.screen');
        return this.takePointer();
      }
      this.escapedAt = performance.now();
      if (this.now?.hud.dialogueCardOpen) {
        const actorId = this.now.hud.dialogueCardActorId;
        const ownerMod = this.now.hud.dialogueCardOwnerMod;
        this.now.hud.closeDialogueCard();
        this.now.mods?.uiEvent(28, actorId, 0, ownerMod);
      }
      this.loosen(() => (this.toggled = true));
    };
    document.addEventListener('pointerlockchange', lock);
    return () => {
      off();
      window.removeEventListener('wheel', wheel, { capture: true });
      document.removeEventListener('pointerlockchange', lock);
    };
  }

  /** The left button came up with the cursor free: on the panel of their station, where nothing drawn hides it, it works the panel. */
  private clickPanel(e: PointerEvent): void {
    const from = this.pressedAt;
    this.pressedAt = null;
    const r = this.now;
    const seat = r?.stations.seat;
    const canvas = this.canvas;
    if (!r || !from || !seat?.panel || !canvas || this.state !== 'running') return;
    if (Math.abs(e.clientX - from[0]) >= CLICK_PX || Math.abs(e.clientY - from[1]) >= CLICK_PX) return;
    const box = canvas.getBoundingClientRect();
    const ray = this.d.viewport.ray([e.clientX - box.left, e.clientY - box.top]);
    const hit = onPanel(ray, seat.panel);
    if (!hit) return;
    const before = r.ship.partAt(ray);
    if (before && before.part !== seat.station && before.distance < hit.distance - HIDES_FT) return;
    r.seated.click(hit.at);
  }

  private get canvas(): HTMLCanvasElement | null {
    return this.d.element.querySelector('canvas');
  }

  /**
   * Without the lock the mouse still looks, to the screen's edge, as in Walk Navigation. The mouse is asked for without the system's acceleration, as the game reads it
   * (MouseRaw, on by default: OpenShoresMain@063e763 src/lib/client/core/auclientglobal.cpp:352; aurawmouse.cpp); where that can't be had, as it comes.
   */
  private takePointer(): void {
    if (this.locked) return;
    const run = this.count;
    requestPointerLockWithFallback(
      this.canvas,
      this.pointerLock,
      () => run === this.count && this.on && this.state !== 'paused' && !this.free,
    );
  }

  private freePointer(): void {
    this.locked = false; // first, so that its change ends nothing
    this.pointerLock.refused = false;
    if (this.canvas && document.pointerLockElement === this.canvas) document.exitPointerLock();
  }

  // ------------------------------------------------------------ leaving

  /**
   * Out of Preview. 'back': the view as it was before. 'here': the view where they stand, turning about what they look at, with that part
   * selected. A place of the crew list: the view turns about it, with its part selected. `say`: why, when it wasn't the user who left.
   */
  leave(how: 'back' | 'here' | CrewPlace, say?: string): void {
    if (!this.on) return;
    let onto: { part: number | null; orbit: Orbit } | null = null;
    if (how === 'here' && this.eye) {
      try {
        // From above the view is left where they stand; else where the camera is.
        onto = this.lookedAt((this.choices.view === 'above' ? this.standing() : null) ?? this.eye);
      } catch (e) {
        console.error('the part looked at could not be found', e); // they leave all the same, to the view as it was
      }
    }
    // The line that is there goes first: what is said as the view catches up (Claude's word on its last step) stays.
    this.d.status('');
    this.over();
    // With the run over the ship is drawn as the design has it again, and its parts have their places.
    if (typeof how !== 'string') onto = this.about(how);
    if (onto) {
      this.d.viewport.orbit = onto.orbit;
      if (onto.part !== null) this.d.select(onto.part);
      this.d.cameraMoved();
    }
    if (say !== undefined) this.d.status(say, 'problem');
    else if (this.problem) this.d.status(this.problem.text, this.problem.kind);
    this.problem = null;
    this.d.ended();
  }

  /** The view about `place`: its part's middle, else its spot. Null where neither is there to be seen. */
  private about(place: CrewPlace): { part: number | null; orbit: Orbit } | null {
    const box = place.part === null ? null : this.d.scene.boxOf([place.part]);
    const target: api.Vec3 | null = place.at ?? (box && [(box.min[0] + box.max[0]) / 2, (box.min[1] + box.max[1]) / 2, (box.min[2] + box.max[2]) / 2]);
    if (!target) return null;
    const size = box ? Math.hypot(box.max[0] - box.min[0], box.max[1] - box.min[1], box.max[2] - box.min[2]) : 0;
    return { part: box ? place.part : null, orbit: { ...this.d.viewport.orbit, target, distance: Math.max(SHOW_FT, 2 * size), ortho: false } };
  }

  /** Ends the run and takes everything off the page again. No part of it can keep the rest from being done. `again`: another begins at once, and keeps the pointer. */
  private over(again = false): void {
    this.count++;
    const r = this.now;
    this.now = null;
    cancelAnimationFrame(this.frame);
    const each: (() => void)[] = [
      ...this.offs,
      () => r?.port?.end(),
      () => r?.hud.end(),
      () => r?.crew.end(),
      () => r?.chat.end(),
      () => r?.mission.end(),
      () => r?.units.end(),
      () => r?.fight.end(),
      () => r?.tune?.end(),
      () => r?.bar.end(),
      () => r?.side.end(),
      () => r?.people.end(),
      () => r?.fightView?.dispose(),
      () => r?.world?.end(),
      () => r?.ground?.end(),
      () => r?.light.end(),
      () => r?.mods?.end(),
      () => r?.stations.end(),
      () => r?.ship.end(),
      () => {
        if (again) return;
        this.shifts.clear();
        this.saveViewsNow();
        this.freePointer();
        swallowClicks(true);
      },
      () => {
        this.keysOpen = this.keysOpen && { goOn: false };
        this.closeKeys();
      },
      () => (this.d.viewport.waits = false),
      () => this.d.viewport.setEye(null),
      () => this.d.holdSteps(false),
      () => {
        if (again) return;
        if (this.guideOpened && this.d.guide()?.shown()) this.d.guide()?.toggle();
        this.guideOpened = false;
        this.whole.end();
      },
    ];
    this.offs = [];
    this.asked = null;
    this.toggled = false;
    this.handKey = null;
    this.lookKey = null;
    this.pressedAt = null;
    this.triggers.clear();
    this.early.clear();
    this.pulled = false;
    this.eye = null;
    this.become('off');
    for (const f of each) {
      try {
        f();
      } catch (e) {
        console.error('a part of Preview could not be put away', e);
      }
    }
  }

  private become(s: PreviewMode['state']): void {
    if ((s === 'off') !== (this.state === 'off')) this.d.hasKeys(s !== 'off');
    this.state = s;
    if (s === 'off') delete document.body.dataset.preview;
    else document.body.dataset.preview = s;
  }

  /** Runs `f`; what it throws ends Preview, in words, with the design and the view as they were. */
  private safely(f: () => void): void {
    try {
      f();
    } catch (e) {
      this.failed(e);
    }
  }

  private failed(e: unknown): void {
    console.error('Preview stopped', e);
    this.leave('back', TEXT.preview.failed);
  }

  // ------------------------------------------------------------ the eye, as an entry and as a view

  /** Where one begins, as chosen before the start. */
  private firstEntry(): PreviewEntry {
    const view = this.entryFromView();
    const { stands, setting } = this.d.start.now;
    if (stands === 'view') return view;
    const box = stands === 'outside' ? this.d.scene.frameBox() : null;
    // Aboard goes by the view too: the room it is in, or looks into, comes first (rust: run.rs Start::found).
    return box ? besideShip(box, view.toward, setting === 'ground') : { ...view, aboard: true };
  }

  private entryFromView(): PreviewEntry {
    const v = this.d.viewport;
    const { toward } = v.basis();
    const ray = v.ray([v.cssSize[0] / 2, v.cssSize[1] / 2]);
    return {
      eye: this.d.stands?.() ?? v.walkersEye(),
      toward: [-toward[0], -toward[1], -toward[2]],
      lookedAt: this.d.surface(ray)?.point ?? null,
      aboard: false,
    };
  }

  private entryFrom(eye: PlacedEye): PreviewEntry {
    const m = eye.at.elements;
    return { eye: [m[12]!, m[13]!, m[14]!], toward: [-m[8]!, -m[9]!, -m[10]!], lookedAt: null, aboard: true };
  }

  /** The view from `eye`, level (the editor's camera has no roll), and the part in its middle. */
  private lookedAt(eye: PlacedEye): { part: number | null; orbit: Orbit } {
    const v = this.d.viewport;
    v.setEye(eye);
    const hit = this.now?.ship.partAt(v.ray([v.cssSize[0] / 2, v.cssSize[1] / 2])) ?? null;
    const { eye: at, toward: f } = this.entryFrom(eye);
    const distance = Math.max(AHEAD_FT, hit?.distance ?? 0);
    return {
      part: hit?.part ?? null,
      // The orbit's eye is target + distance·(sin yaw·cos pitch, cos yaw·cos pitch, sin pitch) (camera-math.ts eyeOf).
      orbit: {
        target: [at[0] + f[0] * distance, at[1] + f[1] * distance, at[2] + f[2] * distance],
        distance,
        yaw: Math.atan2(-f[0], -f[1]),
        pitch: Math.asin(Math.max(-1, Math.min(1, -f[2]))),
        ortho: false,
      },
    };
  }
}

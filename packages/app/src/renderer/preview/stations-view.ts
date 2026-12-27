// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The user at a station, on the page's side (core-rs/rust/src/preview/STATIONS.md): the panel's picture on the station, the
// consoles' displays, the pointer on a panel, the marks before the eye, the turrets, and the glows of the ship at work. The
// core paints and decides; this shows and asks. Nothing here is drawn before a frame says so, which none does while the
// core's `stations::OPEN` is false.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { PREVIEW_STEER, COMMAND_PICTURE, PREVIEW_KEY_REPEAT_MS, PREVIEW_KEYS_REPEAT } from '@drydock-soh/core-rs';
import type { PreviewFrame, PreviewHands, PreviewMark, PreviewPanel, PreviewPanelKey, PreviewPanelKind, PreviewSeat, PreviewShows } from '@drydock-soh/core-rs';
import type { PreviewAsk } from '../../shared/preview-protocol';
import { questions as asked } from '../../shared/questions';
import { GamePictures, pixelTexture } from '../view/game-pictures';
import { ShipGlow } from '../view/ship-glow';
import { ShipModels } from '../view/ship-models';
import { placedRuns, type ShipScene } from '../view/ship-scene';
import type { DocumentHost } from '../worker-host';
import { AirReadings, READINGS_PICTURE } from './air-readings';
import { globeMap } from './globe-maps';
import { VIEW_COLOURS, css } from '../theme';

const bubbles = new WeakMap<api.Design, api.ShieldBubble | null>();

/**
 * The shield's bubble at `seconds`. Its shape goes by every face of the design, which doesn't change while it runs, so the core is asked once, and after
 * that only its picture moves: m_fShieldTexOffset, .0015 a millisecond, over again at 920 (rust: render/hull_states.rs `shield_of`).
 */
export function driftedShield(on: Extract<Parameters<typeof asked.gameShield>[0], { readonly design: unknown }>, seconds: number): api.ShieldBubble | null {
  let bubble = bubbles.get(on.design);
  if (bubble === undefined) bubbles.set(on.design, (bubble = asked.gameShield(on, 0)));
  if (!bubble) return null;
  const o = (seconds * 1_000 * 0.0015) % 920;
  return { ...bubble, offsets: [[0, 0], [o / 20, 0], [0, o / 23], [-o / 40, -o / 23]] };
}

const questions = { ...asked, gameShield: driftedShield };

export type PanelFiles = Extract<PreviewAsk, { type: 'files' }>;

let kept: Promise<PanelFiles | null> | null = null;

/**
 * What the panels are painted with, the names of `preview.pictures` and the two fonts, read by the document worker: some
 * 2.6 MB, asked for once a page and kept. Null when it can't be had, and asked for again the next time.
 */
export function panelFiles(host: Pick<DocumentHost, 'panelFiles'>): Promise<PanelFiles | null> {
  kept ??= host.panelFiles().then(
    (a): PanelFiles | null => {
      if (a.ok) return { type: 'files', pictures: a.pictures, fonts: a.fonts };
      kept = null;
      console.warn('the pictures of the station panels could not be read', 'refused' in a ? a.refused : 'the document has gone');
      return null;
    },
    (e: unknown) => {
      kept = null;
      console.warn('the pictures of the station panels could not be read', e);
      return null;
    },
  );
  return kept;
}

// ------------------------------------------------------------------ the pointer

/** How near and how far from the eye a panel answers, in feet: 0.9 ft and 10 m (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:4842-4868). */
const NEAREST_FT = 0.9;
const FARTHEST_FT = 32.8084;

/**
 * Where the pointer's ray meets the panel, `at` 0 to 1 along its lower and its left edge, and how far off; null beside it,
 * or out of reach. By its four corners, taken as two triangles as the game's quad is. What hides the panel is the caller's to ask.
 */
export function onPanel(ray: THREE.Ray, panel: NonNullable<PreviewSeat['panel']>): { readonly at: readonly [number, number]; readonly distance: number } | null {
  const corner = (i: number): THREE.Vector3 => new THREE.Vector3(panel[3 * i]!, panel[3 * i + 1]!, panel[3 * i + 2]!);
  const [ll, lr, ur, ul] = [corner(0), corner(1), corner(2), corner(3)];
  const hit = new THREE.Vector3();
  const share = new THREE.Vector3();
  for (const [a, b, c, ua, ub, uc] of [
    [ll, lr, ur, [0, 0], [1, 0], [1, 1]],
    [ll, ur, ul, [0, 0], [1, 1], [0, 1]],
  ] as const) {
    if (!ray.intersectTriangle(a, b, c, false, hit) || !THREE.Triangle.getBarycoord(hit, a, b, c, share)) continue;
    const distance = hit.distanceTo(ray.origin);
    if (distance < NEAREST_FT || distance > FARTHEST_FT) return null;
    const along = (k: 0 | 1): number => Math.max(0, Math.min(1, share.x * ua[k] + share.y * ub[k] + share.z * uc[k]));
    return { at: [along(0), along(1)], distance };
  }
  return null;
}

// ------------------------------------------------------------------ the keys and the pointer of one who sits

/**
 * What one who sits does between two steps. **Sitting down changes no mode**: the mouse goes on looking, or the cursor
 * stays free, by the same right click, Enter and held key as for one who walks (OpenShoresMain@063e763
 * src/lib/designer/core/audesignerview.cpp:9173-9191). preview-mode.ts says which key and which click is whose.
 */
export class SeatedHands {
  /** The keys down that steer, by code, and PREVIEW_STEER's bit of each. */
  private readonly held = new Map<string, number>();
  private since = 0;
  private keys: PreviewPanelKey[] = [];
  /** The panel's keys that go on while held, by code: the name, and the time up to which it has been sent. */
  private readonly repeats = new Map<string, { readonly key: PreviewPanelKey; sent: number }>();
  private clicks: (readonly [number, number])[] = [];
  private stick: [number, number] = [0, 0];
  private becomes: PreviewPanelKind | null = null;

  /** The command seat they sit in is to become this station. */
  become(kind: PreviewPanelKind): void {
    this.becomes = kind;
  }

  /** Which way a held key lifts the ship: 1 up, -1 down, 0 neither or both. */
  get lift(): number {
    let bits = 0;
    for (const bit of this.held.values()) bits |= bit;
    return Math.sign(bits & PREVIEW_STEER.up) - Math.sign(bits & PREVIEW_STEER.down);
  }

  down(code: string, bit: number): void {
    this.held.set(code, bit);
    this.since |= bit;
  }

  up(code: string, now: number): void {
    this.held.delete(code);
    this.repeat(now);
    for (const k of this.repeats.keys()) if (k === code || k.startsWith(`${code} `)) this.repeats.delete(k);
  }

  /** A key of the panel went down at `now`, in ms: sent once, and if it goes on while held, again every PREVIEW_KEY_REPEAT_MS. */
  press(code: string, key: PreviewPanelKey, now: number): void {
    this.keys.push(key);
    if (PREVIEW_KEYS_REPEAT.has(key)) this.repeats.set(code, { key, sent: now });
  }

  /** What the held keys have come to by `now`. After a long stop of the page only the last second counts. */
  private repeat(now: number): void {
    for (const r of this.repeats.values()) {
      const times = Math.max(0, Math.floor((now - r.sent) / PREVIEW_KEY_REPEAT_MS));
      r.sent += times * PREVIEW_KEY_REPEAT_MS;
      for (let i = Math.min(times, 100); i > 0; i--) this.keys.push(r.key);
    }
  }

  /** The mouse went so far, in pixels, right and down, while it is the helm's stick. */
  fly(dx: number, dy: number): void {
    if (!Number.isFinite(dx) || !Number.isFinite(dy)) return;
    this.stick = [this.stick[0] + dx, this.stick[1] + dy];
  }

  click(at: readonly [number, number]): void {
    this.clicks.push(at);
  }

  /** What has come since the last call. */
  take(now: number): PreviewHands {
    this.repeat(now);
    let steer = this.since;
    for (const bit of this.held.values()) steer |= bit;
    const hands: PreviewHands = { steer, stick: this.stick, clicks: this.clicks, keys: this.keys, ...(this.becomes === null ? {} : { becomes: this.becomes }) };
    this.becomes = null;
    this.since = 0;
    this.keys = [];
    this.clicks = [];
    this.stick = [0, 0];
    return hands;
  }

  /** Lets every key go and forgets the rest: they got up, the cursor was freed, the window left. */
  clear(): void {
    this.held.clear();
    this.repeats.clear();
    this.take(0);
  }
}

// ------------------------------------------------------------------ the view

/** The kinds in the order of the game's part types, stations and consoles alike. */
const KINDS: readonly PreviewPanelKind[] = ['command', 'engineer', 'fireControl', 'helm', 'surgery', 'navigation', 'power', 'sensors', 'shields', 'transporter'];
/** The picture each console's large display starts with, by kind (rust: render/game_models.rs display_of). The command console has no display. */
const DISPLAY_PICTURE: Readonly<Partial<Record<PreviewPanelKind, string>>> = {
  engineer: 'ec_Console.bmp',
  fireControl: 'txConsoleWeapon.bmp',
  helm: 'pc_Console.bmp',
  surgery: 'txConsoleSurgery.bmp',
  navigation: 'txConsoleNav.bmp',
  power: 'dc_Console.bmp',
  sensors: 'sc_Console.bmp',
  shields: 'txConsoleShield.bmp',
  transporter: 'txConsoleTransporter.bmp',
};
const LOWER_PICTURE = 'txConsole_Lower.bmp';
/**
 * The alert screens' pictures, dim on odd seconds (rust: render/game_screens.rs alert_picture). Green too: until then the parts show their icon in the
 * editor's view, which is red.
 */
const ALERT_PICTURE: Readonly<Record<PreviewShows['alert'], readonly [string, string]>> = {
  green: ['AlertGreen.png', 'AlertGreen.png'],
  yellow: ['AlertYellowBright.png', 'AlertYellowDim.png'],
  red: ['AlertRedBright.png', 'AlertRedDim.png'],
};
const MARKS_ORDER = 1_000;
/** A strobe is lit for five of the game's pictures once a second (m_StrobesLit, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1106-1109): so long at 60 a second. */
const STROBE_MS = 83;

/** A turret drawn otherwise than stored: its drawing as stored, and the attributes the part's mesh had. */
interface Posed {
  readonly mesh: THREE.Mesh;
  readonly from: NonNullable<ReturnType<typeof questions.drawPart>>;
  readonly position: THREE.BufferAttribute;
  readonly normal: THREE.BufferAttribute;
}

export interface StationsDeps {
  host(): DocumentHost;
}

export class StationsView {
  /** Where the user sits, as the last frame has it. */
  seat: PreviewSeat | null = null;
  /** How far up the head is tilted, in radians, by the last frame. */
  tilt = 0;
  private ended = false;
  private readonly pictures: GamePictures;
  /** The panels' pictures, by kind, the consoles' lower display, and what every Mission Status on a wall shows. */
  private readonly panels = new Map<PreviewPanelKind | 'lower' | 'mission', THREE.DataTexture>();
  /** What stands in place of a screen's own material, by that material and the picture. */
  private readonly screens = new Map<string, THREE.MeshBasicMaterial>();
  private stations: { readonly id: number; readonly kind: PreviewPanelKind }[] | null = null;
  private alerts: number[] | null = null;
  private missions: number[] | null = null;
  private maps: number[] | null = null;
  /** The globes' maps by their places; null while one is made, and for one that can't be. */
  private readonly globes = new Map<number, THREE.Texture | null>();
  private air: AirReadings | null = null;
  private consoles: ShipModels | null = null;
  private consolesAsked = false;
  private readonly posed = new Map<number, Posed>();
  private shows: PreviewShows | null = null;
  private glow: ShipGlow | null = null;
  /** Whether the bubble is drawn here; else the fight's picture draws it, with its sides and what hits it (fight-view.ts). */
  drawsBubble = true;
  private bubble: api.ShieldBubble | null = null;
  private glowKey = '';
  private readonly marks: Marks;

  constructor(
    private readonly scene: ShipScene,
    private readonly design: api.Design,
    private readonly d: StationsDeps,
  ) {
    this.pictures = new GamePictures(
      async (file) => {
        const a = await d.host().interior<'gamePicture'>({ kind: 'gamePicture', file });
        return a.ok ? a.found : 'refused' in a ? null : undefined;
      },
      () => {
        if (this.ended) return;
        this.consoles?.picturesChanged();
        this.marks.changed();
      },
    );
    this.marks = new Marks(this.pictures);
  }

  /** After the ship's own `begin`, which starts the run that the marks are drawn in. */
  begin(): void {
    this.scene.addToRun(this.marks.group);
    // Now, while the document's design is the one that runs: they are answered from it as it is when asked.
    this.askConsoles();
  }

  /** What the frame has of the stations: a picture only where a pixel of it changed, so only then is it sent to the card. */
  follow(frame: PreviewFrame): void {
    const s = frame.stations;
    const c = frame.camera;
    const b = frame.body;
    // The eye looks along its own -z; the body's z is up. Both row by row.
    this.tilt = Math.asin(Math.max(-1, Math.min(1, -(c[2]! * b[2]! + c[6]! * b[6]! + c[10]! * b[10]!))));
    const showed = this.commandShows;
    this.seat = s.seat;
    if (this.commandShows !== showed) this.consoles?.picturesChanged();
    if (this.commandShows !== showed) this.consoles?.follow();
    if (s.seat || s.lower) this.askConsoles();
    if (s.panel?.kind) this.paint(s.panel.kind, s.panel);
    if (s.lower) this.paint('lower', s.lower);
    if (s.mission) this.paint('mission', s.mission);
    s.turrets.forEach((id, i) => this.pose(id, s.turretPoses[2 * i]!, s.turretPoses[2 * i + 1]!));
    if (s.shows) this.shows = s.shows;
    if (this.shows) {
      this.glows(this.shows, frame.now);
      this.alert(this.shows.alert, frame.now);
    }
    this.dressStations();
    this.map(s.over);
    this.breathe(s.readings, frame.now);
    this.marks.take(s.marks);
  }

  /** The head-up display's strength, 0 to 10, and whether screen elements show at all (the game's `,` `.` and Shift+Esc). */
  hud(strength: number, shown: boolean): void {
    this.marks.set(strength, shown);
  }

  /** Before a picture is drawn by `camera`, `high` pixels of the device tall. */
  draw(camera: THREE.Camera, high: number): void {
    this.glow?.place(camera, high);
    this.marks.draw(high);
  }

  /** Takes it all away, before the ship's own `end`. It is called after a `begin` that failed too, and must not throw. */
  end(): void {
    this.ended = true;
    this.seat = null;
    for (const p of this.posed.values()) {
      p.mesh.geometry.setAttribute('position', p.position);
      p.mesh.geometry.setAttribute('normal', p.normal);
      p.mesh.geometry.computeBoundingBox();
      p.mesh.geometry.computeBoundingSphere();
    }
    this.posed.clear();
    this.consoles?.group.removeFromParent();
    this.consoles?.dispose();
    this.consoles = null;
    this.glow?.group.removeFromParent();
    this.glow?.dispose();
    this.glow = null;
    this.marks.dispose();
    for (const m of this.screens.values()) m.dispose();
    this.screens.clear();
    for (const t of this.panels.values()) t.dispose();
    this.panels.clear();
    for (const t of this.globes.values()) t?.dispose();
    this.globes.clear();
    this.air?.dispose();
    this.air = null;
    this.pictures.dispose();
  }

  // ---------------------------------------------------------- the panels' pictures

  private paint(key: PreviewPanelKind | 'lower' | 'mission', p: PreviewPanel): void {
    const had = this.panels.get(key);
    if (had) {
      had.image = { data: p.px as Uint8Array<ArrayBuffer>, width: p.w, height: p.h };
      had.needsUpdate = true;
      return;
    }
    const t = pixelTexture({ px: p.px, w: p.w, h: p.h, repeat: false }, true);
    // The game's own texels, sharp close up.
    t.magFilter = THREE.NearestFilter;
    this.panels.set(key, t);
    this.consoles?.picturesChanged();
  }

  /** The other station that the command seat they sit in shows, with the seat's part; null: none does. */
  private get commandShows(): string | null {
    const s = this.seat;
    return s?.chair.length && s.kind !== null && s.kind !== 'command' ? `${s.station} ${s.kind}` : null;
  }

  /** Command stations that have shown another station's picture in this run, and so need their own again. */
  private readonly turned = new Set<number>();

  /** Every station of a kind shows the kind's picture, a command seat that of the station it has become, and every Mission Status the same one (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3184-3198). */
  private dressStations(): void {
    if (!this.panels.size) return;
    this.stations ??= this.scene.ids().flatMap((id) => {
      const type = api.getPart(this.design, id)?.type ?? -1;
      const kind = KINDS[type - api.PART_TYPES.StationCommand];
      return kind ? [{ id, kind }] : [];
    });
    for (const s of this.stations) {
      if (s.kind === 'command') {
        const as = this.seat?.station === s.id ? (this.seat.kind ?? 'command') : 'command';
        if (as !== 'command') this.turned.add(s.id);
        const t = this.panels.get(as) ?? (as === 'command' && this.turned.has(s.id) ? this.pictures.texture(COMMAND_PICTURE, true) : null);
        // By its part, as two command seats can show different pictures.
        if (t) this.wear(s.id, `command ${s.id}`, t);
        continue;
      }
      const t = this.panels.get(s.kind);
      if (t) this.wear(s.id, s.kind, t);
    }
    const mission = this.panels.get('mission');
    if (mission) for (const id of (this.missions ??= this.ofType(api.PART_TYPES.StatusMission))) this.wear(id, 'mission', mission);
  }

  /** Every World Map shows the globe in whose zone the ship is, and the wormhole's stars elsewhere or until its map is made (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15993-16030). */
  private map(over: number | null): void {
    this.maps ??= this.ofType(api.PART_TYPES.StatusWorldMap);
    if (!this.maps.length) return;
    if (over !== null && !this.globes.has(over)) {
      this.globes.set(over, null);
      globeMap(over).then(
        (m) => {
          if (!this.ended) this.globes.set(over, pixelTexture({ ...m, repeat: false }, true));
        },
        (e: unknown) => console.warn('the map of the world could not be made', e),
      );
    }
    const t = (over === null ? null : this.globes.get(over)) ?? this.pictures.texture('WormholeSpace.png', true);
    if (t) for (const id of this.maps) this.wear(id, 'map', t);
  }

  /** The readings over the Life Support displays, whose own picture and light stay. */
  private breathe(readings: Uint32Array | null, now: number): void {
    if (readings?.length) {
      if (this.air) this.air.take(readings);
      else {
        this.air = new AirReadings(readings, (id) => questions.drawPart({ design: this.design, companion: api.EMPTY_COMPANION }, id)?.position ?? null);
        this.scene.addToRun(this.air.mesh);
      }
    }
    this.air?.follow(now, this.pictures.texture(READINGS_PICTURE, true));
  }

  private ofType(type: number): number[] {
    return this.scene.ids().filter((id) => api.getPart(this.design, id)?.type === type);
  }

  private alert(alert: PreviewShows['alert'], now: number): void {
    this.alerts ??= this.ofType(api.PART_TYPES.StatusAlert);
    const file = ALERT_PICTURE[alert][Math.floor(now / 1_000) % 2]!;
    const t = this.pictures.texture(file, true);
    if (t) for (const id of this.alerts) this.wear(id, 'alert', t);
  }

  /** Puts `picture`, unlit, on the faces of part `id` that show a picture of the part's own. `what` names the screen's use of it. */
  private wear(id: number, what: string, picture: THREE.Texture): void {
    const mesh = this.scene.object(id) as THREE.Mesh | null;
    if (!mesh || !Array.isArray(mesh.material)) return;
    const materials = mesh.material;
    materials.forEach((m, i) => {
      const source = m.userData.source as { readonly kind?: string } | undefined;
      if (source?.kind !== 'own') return;
      const key = `${what}|${m.uuid}`;
      let mine = this.screens.get(key);
      if (!mine) {
        const { side, depthFunc, polygonOffset, polygonOffsetFactor, polygonOffsetUnits } = m;
        mine = new THREE.MeshBasicMaterial({ side, depthFunc, polygonOffset, polygonOffsetFactor, polygonOffsetUnits });
        // What it stands for, so that the next picture of this screen takes the same place.
        mine.userData = { source: { kind: 'screen' }, of: m };
        this.screens.set(key, mine);
      }
      if (mine.map !== picture) {
        mine.map = picture;
        mine.needsUpdate = true;
      }
      materials[i] = mine;
    });
    // One dressed before, whose picture is another now (the alert's).
    materials.forEach((m) => {
      if (m.userData.of === undefined || !(m instanceof THREE.MeshBasicMaterial) || m.map === picture) return;
      m.map = picture;
      m.needsUpdate = true;
    });
  }

  // ---------------------------------------------------------- the consoles

  /** The seats and screens of the old-style consoles, which the running ship's own parts don't draw: asked for once a run. */
  private askConsoles(): void {
    if (this.consolesAsked) return;
    this.consolesAsked = true;
    void this.d.host().interior<'gameModels'>({ kind: 'gameModels', commandScreens: true }).then(
      (a) => {
        if (this.ended) return;
        if (!a.ok && !('refused' in a)) return void (this.consolesAsked = false); // a step was on its way: asked again
        if (!a.ok) return console.warn('the consoles could not be placed', a.refused);
        const { ConsoleCommand, ConsoleTransporter } = api.PART_TYPES;
        const placed = a.found.placed.filter((p) => {
          const type = api.getPart(this.design, p.part)?.type ?? -1;
          return type >= ConsoleCommand && type <= ConsoleTransporter;
        });
        const models = new ShipModels(
          this.scene,
          (file) => this.consolePicture(file),
          // A command console is a chair alone, and has a screen while it shows another station.
          (of) => of.kind === 'consoleSeat' || api.getPart(this.design, of.part)?.type !== ConsoleCommand || (this.commandShows !== null && this.seat?.station === of.part),
        );
        this.consoles = models;
        models.show({ ...a.found, placed });
        // The running ship is whole, whatever the editor's view cuts.
        (models.group.userData.onClip as (planes: readonly THREE.Plane[]) => void)([]);
        this.scene.addToRun(models.group);
      },
      (e: unknown) => console.warn('the consoles could not be placed', e),
    );
  }

  private consolePicture(file: string): THREE.Texture | null {
    if (file === COMMAND_PICTURE) return (this.seat?.kind && this.panels.get(this.seat.kind)) ?? null;
    const kind = file === LOWER_PICTURE ? 'lower' : KINDS.find((k) => DISPLAY_PICTURE[k] === file);
    return (kind && this.panels.get(kind)) ?? this.pictures.texture(file, true);
  }

  // ---------------------------------------------------------- the turrets

  /** A turret turned and tilted so far, in radians, over the drawing of the whole part (core-rs/rust/src/build/TURRET.md, "Showing it"). */
  private pose(id: number, turn: number, tilt: number): void {
    const mesh = this.scene.object(id) as THREE.Mesh | null;
    if (!mesh) return;
    let p = this.posed.get(id);
    if (!p) {
      const from = questions.drawPart({ design: this.design, companion: api.EMPTY_COMPANION }, id);
      const position = mesh.geometry.getAttribute('position') as THREE.BufferAttribute;
      const normal = mesh.geometry.getAttribute('normal') as THREE.BufferAttribute;
      if (!from || from.position.length !== position.array.length) return;
      p = { mesh, from, position, normal };
      this.posed.set(id, p);
      mesh.geometry.setAttribute('position', new THREE.BufferAttribute(from.position.slice(), 3));
      mesh.geometry.setAttribute('normal', new THREE.BufferAttribute(from.normal.slice(), 3));
    }
    const at = api.turretPose(this.design, id, { turn, tilt });
    const drawn = placedRuns(p.from, at.starts, at.matrices);
    for (const [name, array] of [['position', drawn.position], ['normal', drawn.normal]] as const) {
      const attribute = mesh.geometry.getAttribute(name) as THREE.BufferAttribute;
      (attribute.array as Float32Array).set(array);
      attribute.needsUpdate = true;
    }
    mesh.geometry.computeBoundingBox();
    mesh.geometry.computeBoundingSphere();
  }

  // ---------------------------------------------------------- what glows

  /** The ship's lamps outside, by the design; asked once, when the first of them is lit. */
  private lamps: api.ShipLamps | null = null;
  private lit: { readonly key: string; readonly sprites: readonly api.LampSprite[] } = { key: '', sprites: [] };

  /** The bubble while the shields are up, for who draws it. */
  get shield(): api.ShieldBubble | null {
    return (this.bubble ??= questions.gameShield({ design: this.design, companion: api.EMPTY_COMPANION }, 0));
  }

  /** The lamps by their switches, and the shield's bubble as the look "As in game" draws it. The engines' glow and trail are the flight's (flying.ts). */
  private glows(shows: PreviewShows, now: number): void {
    const shield = shows.state === 'shields';
    const { head, navigation, beacons } = shows.lights;
    const strobe = shows.lights.strobes && now % 1_000 < STROBE_MS;
    // The shield drifts, thirty times a second; a beacon turns in every frame.
    const lamps = `${head}|${navigation}|${strobe}`;
    const key = `${lamps}|${beacons ? now : null}|${shield ? Math.floor(now / 33) : null}`;
    if (key === this.glowKey) return;
    this.glowKey = key;
    if (!this.glow) {
      this.glow = new ShipGlow((file) => this.pictures.texture(file, false), []);
      this.scene.addToRun(this.glow.group);
    }
    const on = { design: this.design, companion: api.EMPTY_COMPANION };
    if (head || navigation || strobe || beacons) this.lamps ??= questions.lookLamps(on);
    if (this.lit.key !== lamps) {
      const by = { head, navigation, strobe };
      this.lit = { key: lamps, sprites: (this.lamps?.sprites ?? []).filter((s) => by[s.of]) };
    }
    this.glow.show({
      sprites: this.lit.sprites,
      streaks: null,
      shield: shield && this.drawsBubble ? questions.gameShield(on, now / 1_000) : null,
      ...(beacons && this.lamps ? { beacons: { all: this.lamps.beacons, turn: ((now % 1_000) / 1_000) * 2 * Math.PI } } : {}),
    });
  }
}

// ------------------------------------------------------------------ the marks before the eye

/**
 * A mark's own places are in half view heights, from the middle of the view or from where a place of the ship is seen
 * (rust: preview/panels/marks.rs). The shader places them, so they are right for whatever camera draws them, at any
 * window size. A place out of view stays at the edge; behind the viewer it goes to the left or right edge, x turned
 * about (OpenShoresMain@063e763 src/lib/atom/parts/dpstation.cpp:545-573).
 */
const MARK_VERTEX = `
uniform vec3 uPlace;
uniform float uHasPlace;
uniform float uEdge;
uniform float uAhead;
uniform float uBehind;
uniform float uHalfPx;
uniform float uSnap;
attribute vec3 uvq;
varying vec3 vUvq;
void main() {
  vUvq = uvq;
  float f = projectionMatrix[1][1];
  float aspect = f / projectionMatrix[0][0];
  vec2 from = vec2(0.0);
  float size = uAhead;
  if (uHasPlace > 0.5) {
    vec3 seen = (modelViewMatrix * vec4(uPlace, 1.0)).xyz;
    vec2 most = vec2(aspect, 1.0) * uEdge;
    if (seen.z > 0.0) {
      from = vec2(seen.x < 0.0 ? -most.x : most.x, 0.0);
      size = uBehind;
    } else {
      from = clamp(seen.xy * f / max(-seen.z, 0.000001), -most, most);
    }
  }
  vec2 at = from + position.xy * size;
  if (uSnap > 0.5) at = floor(at * uHalfPx + 0.5) / uHalfPx;
  gl_Position = vec4(at.x / aspect, at.y, 0.0, 1.0);
}
`;

/** Stored values in and out, as the game blends them. */
const MARK_FRAGMENT = `
uniform vec4 uColor;
uniform sampler2D uMap;
uniform float uHasMap;
uniform float uDim;
varying vec3 vUvq;
void main() {
  vec4 texel = uHasMap > 0.5 ? texture2D(uMap, vUvq.xy / vUvq.z) : vec4(1.0);
  if (uDim > 0.5) texel.rgb *= texel.a;
  gl_FragColor = texel * uColor;
}
`;

function markMaterial(): THREE.ShaderMaterial {
  return new THREE.ShaderMaterial({
    vertexShader: MARK_VERTEX,
    fragmentShader: MARK_FRAGMENT,
    uniforms: {
      uPlace: { value: new THREE.Vector3() },
      uHasPlace: { value: 0 },
      uEdge: { value: 1 },
      uAhead: { value: 1 },
      uBehind: { value: 1 },
      uHalfPx: { value: 1 },
      uSnap: { value: 0 },
      uColor: { value: new THREE.Vector4() },
      uMap: { value: null },
      uHasMap: { value: 0 },
      uDim: { value: 0 },
    },
    transparent: true,
    depthTest: false,
    depthWrite: false,
    side: THREE.DoubleSide,
    blendSrc: THREE.SrcColorFactor,
    blendDst: THREE.OneMinusSrcColorFactor,
    blendSrcAlpha: THREE.ZeroFactor,
    blendDstAlpha: THREE.OneFactor,
  });
}

function markShape(corners: number): THREE.BufferGeometry {
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.BufferAttribute(new Float32Array(3 * corners), 3));
  g.setAttribute('uvq', new THREE.BufferAttribute(new Float32Array(3 * corners), 3));
  if (corners === 4) g.setIndex([0, 1, 2, 0, 2, 3]);
  return g;
}

/**
 * The corners' picture places with a weight each, so that a trapezoid shows its picture as the flat piece in perspective
 * that it is (the heading tape lies on a tilted cylinder): by where the diagonals cross. Two plain triangles would bend
 * the picture along one diagonal. A parallelogram comes out with one weight all over.
 */
export function weighted(corners: readonly number[], uv: readonly number[]): number[] {
  const [ax, ay, bx, by, cx, cy, dx, dy] = corners as [number, number, number, number, number, number, number, number];
  const across = (cx - ax) * (dy - by) - (cy - ay) * (dx - bx);
  const s = ((bx - ax) * (dy - by) - (by - ay) * (dx - bx)) / across;
  const t = ((bx - ax) * (cy - ay) - (by - ay) * (cx - ax)) / across;
  const crosses = Number.isFinite(s) && Number.isFinite(t) && s > 0 && s < 1 && t > 0 && t < 1;
  const weight = crosses ? [1 / (1 - s), 1 / (1 - t), 1 / s, 1 / t] : [1, 1, 1, 1];
  return weight.flatMap((q, i) => [uv[2 * i]! * q, uv[2 * i + 1]! * q, q]);
}

/** The digits' height as a share of the font's size. */
const DIGIT_HEIGHT = 0.716;
/** Pixels round the digits of a text's picture: at the sides, and below the baseline. */
const PAD_X = 2;
const PAD_Y = 3;

class Marks {
  readonly group = new THREE.Group();
  private readonly quads: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>[] = [];
  private readonly lines: THREE.Line<THREE.BufferGeometry, THREE.ShaderMaterial>[] = [];
  private readonly words = new Map<string, THREE.CanvasTexture>();
  private now: readonly PreviewMark[] = [];
  private high = 0;
  private dirty = false;
  private strength = 5;
  private shown = true;

  constructor(private readonly pictures: GamePictures) {
    this.group.name = 'marks before the eye';
    this.group.renderOrder = MARKS_ORDER;
  }

  take(marks: readonly PreviewMark[]): void {
    this.dirty ||= marks.length > 0 || this.now.length > 0;
    this.now = marks;
  }

  set(strength: number, shown: boolean): void {
    this.strength = strength;
    this.shown = shown;
    this.dirty = true;
  }

  /** A picture has come. */
  changed(): void {
    this.dirty = true;
  }

  draw(high: number): void {
    if (high <= 0 || (!this.dirty && high === this.high)) return;
    this.high = high;
    this.dirty = false;
    const half = high / 2;
    let quads = 0;
    let lines = 0;
    const used = new Set<string>();
    this.now.forEach((mark, order) => {
      // How much of it shows: a mark of the head-up display goes by the strength the user set, in tenths.
      const share = !this.shown ? 0 : mark.hud ? this.strength / 10 : 1;
      if (share === 0) return;
      const what = mark.what;
      let mesh: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial> | THREE.Line<THREE.BufferGeometry, THREE.ShaderMaterial>;
      let map: THREE.Texture | null = null;
      let corners: readonly number[];
      let uvq: readonly number[];
      if (what.kind === 'line') {
        mesh = this.lines[lines] ?? this.more(this.lines, new THREE.Line(markShape(2), markMaterial()));
        lines++;
        corners = what.ends;
        uvq = [0, 0, 1, 0, 0, 1];
      } else {
        if (what.kind === 'piece') {
          map = this.pictures.texture(what.picture, false);
          corners = what.corners;
          uvq = weighted(what.corners, what.uv);
        } else {
          const px = Math.max(1, Math.round(what.high * half));
          const key = `${px} ${what.words}`;
          used.add(key);
          let t = this.words.get(key);
          if (!t) this.words.set(key, (t = written(what.words, px)));
          map = t;
          const canvas = t.image as HTMLCanvasElement;
          const [x, y] = [what.at[0]! - PAD_X / half, what.at[1]! - PAD_Y / half];
          const [w, h] = [canvas.width / half, canvas.height / half];
          corners = [x, y, x + w, y, x + w, y + h, x, y + h];
          uvq = [0, 0, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1];
        }
        if (!map) return;
        mesh = this.quads[quads] ?? this.more(this.quads, new THREE.Mesh(markShape(4), markMaterial()));
        quads++;
      }
      const position = mesh.geometry.getAttribute('position') as THREE.BufferAttribute;
      for (let i = 0; 2 * i < corners.length; i++) position.setXYZ(i, corners[2 * i]!, corners[2 * i + 1]!, 0);
      position.needsUpdate = true;
      const at = mesh.geometry.getAttribute('uvq') as THREE.BufferAttribute;
      (at.array as Float32Array).set(uvq);
      at.needsUpdate = true;
      const u = mesh.material.uniforms;
      u.uHasPlace!.value = mark.place ? 1 : 0;
      if (mark.place) (u.uPlace!.value as THREE.Vector3).fromArray(mark.place);
      u.uEdge!.value = mark.edge;
      u.uAhead!.value = mark.ahead;
      u.uBehind!.value = mark.behind;
      u.uHalfPx!.value = half;
      u.uSnap!.value = what.kind === 'text' ? 1 : 0;
      const color = (u.uColor!.value as THREE.Vector4).fromArray(mark.color);
      // Laid on as light, a mark goes by its colors and not its alpha, so those are dimmed too.
      if (mark.glows) color.multiplyScalar(share);
      else color.w *= share;
      u.uMap!.value = map;
      u.uHasMap!.value = map ? 1 : 0;
      u.uDim!.value = what.kind === 'text' && mark.glows ? 1 : 0;
      mesh.material.blending = mark.glows ? THREE.CustomBlending : THREE.NormalBlending;
      mesh.renderOrder = order;
      mesh.visible = true;
    });
    for (const m of this.quads.slice(quads)) m.visible = false;
    for (const m of this.lines.slice(lines)) m.visible = false;
    for (const [key, t] of this.words) {
      if (used.has(key)) continue;
      t.dispose();
      this.words.delete(key);
    }
  }

  dispose(): void {
    for (const m of [...this.quads, ...this.lines]) {
      m.geometry.dispose();
      m.material.dispose();
    }
    this.quads.length = 0;
    this.lines.length = 0;
    for (const t of this.words.values()) t.dispose();
    this.words.clear();
    this.group.clear();
    this.group.removeFromParent();
    this.now = [];
  }

  private more<T extends THREE.Object3D>(pool: T[], made: T): T {
    made.frustumCulled = false;
    made.raycast = () => undefined;
    pool.push(made);
    this.group.add(made);
    return made;
  }
}

/** `words` in white, their digits `px` pixels of the device high. */
function written(words: string, px: number): THREE.CanvasTexture {
  const canvas = document.createElement('canvas');
  const g = canvas.getContext('2d')!;
  const font = `${px / DIGIT_HEIGHT}px "Liberation Sans", Arial, Helvetica, sans-serif`;
  g.font = font;
  canvas.width = Math.ceil(g.measureText(words).width) + 2 * PAD_X;
  canvas.height = px + 2 * PAD_Y;
  g.font = font; // a new size clears it
  g.fillStyle = css(VIEW_COLOURS.light);
  g.fillText(words, PAD_X, canvas.height - PAD_Y);
  const t = new THREE.CanvasTexture(canvas);
  t.generateMipmaps = false;
  t.minFilter = THREE.LinearFilter;
  return t;
}

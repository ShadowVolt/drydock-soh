// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The buttons at the right edge of the view: what one can do where one is, with the game's words, its pictures and its order (DaPerson::EnumViewControls,
// OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4614-4910; drawn by RenderControlButtons, src/lib/designer/core/audesignerview.cpp:17205-17460).
// As there they are always seen and are for the free cursor, and a press on one leaves the cursor free. **Otherwise than there** what can't be had now is
// gray with its reason, where the game leaves it out; the station a command seat shows is marked, where the game leaves that out too; and each has its key.
import type { GamePicture } from '@drydock-soh/core/api';
import type { PreviewChair, PreviewDoes, PreviewPanelKey, PreviewPanelKind, PreviewPrompt, PreviewSeat } from '@drydock-soh/core-rs';
import { sameChord, withKeys, type ActionId, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';

/** The stations a command seat can become, itself first, in the game's order (rust: stations.rs CHAIR). */
export const CHAIR_KINDS = Object.freeze(['command', 'engineer', 'fireControl', 'helm', 'navigation', 'sensors', 'shields'] as const);
export type ChairKind = (typeof CHAIR_KINDS)[number];

/** The key of each. */
export const CHAIR_ACTION: Readonly<Record<ChairKind, ActionId>> = Object.freeze({
  command: 'preview.command.asCommand',
  engineer: 'preview.command.asEngineer',
  fireControl: 'preview.command.asFireControl',
  helm: 'preview.command.asHelm',
  navigation: 'preview.command.asNavigator',
  sensors: 'preview.command.asSensors',
  shields: 'preview.command.asShields',
});

const CHAIR_PICTURE: Readonly<Record<ChairKind, string>> = Object.freeze({
  command: 'dp_CmdConsole.png',
  engineer: 'dp_EngineerConsole.png',
  fireControl: 'dp_FireControlConsole.png',
  helm: 'dp_PilotConsole.png',
  navigation: 'dp_NavConsole.png',
  sensors: 'dp_SensorConsole.png',
  shields: 'dp_ShieldConsole.png',
});

const isChair = (k: PreviewPanelKind): k is ChairKind => (CHAIR_KINDS as readonly PreviewPanelKind[]).includes(k);

/** What a button does: what its key does. */
export type SideDoes = { readonly kind: 'become'; readonly as: ChairKind } | { readonly kind: 'panel'; readonly key: PreviewPanelKey } | { readonly kind: 'wish'; readonly does: PreviewDoes };

export interface SideEntry {
  readonly id: string;
  readonly words: string;
  /** The game's picture on it, by its file. */
  readonly picture: string;
  /** The key that does the same, and for a lift's stop which of its keys. */
  readonly action: ActionId | null;
  readonly digit?: number;
  /** One of a set, and whether it is the one in force; null for what is pressed once each time. */
  readonly on: boolean | null;
  /** Why it can't be done now; null when it can. */
  readonly why: string | null;
  readonly does: SideDoes;
}

/** Why the command seat can't become that station now, in words; null when it can. */
export function cannotText(c: PreviewChair): string | null {
  const t = TEXT.preview.side.cannot;
  if (c.cannot === null || !isChair(c.kind)) return null;
  return c.cannot === 'noStation' || c.cannot === 'noCrew' ? t[c.cannot][c.kind] : t[c.cannot];
}

/** What the buttons go by. */
export interface SideState {
  readonly seat: PreviewSeat | null;
  readonly prompts: readonly PreviewPrompt[];
  readonly suitLight: boolean;
}

/** A lift's stops with a digit of their own. */
const STOP_KEYS = 10;

/** The buttons there are now, in the game's order: the door or lift looked at (DaSc::EnumViewPanelControls, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5174-5203), then what one has where one sits, the room's lights, and what one carries. */
export function sideEntries({ seat, prompts, suitLight }: SideState): SideEntry[] {
  const t = TEXT.preview.side;
  const once = (id: string, words: string, picture: string, action: ActionId | null, does: SideDoes): SideEntry => ({ id, words, picture, action, on: null, why: null, does });
  const wish = (does: PreviewDoes): SideDoes => ({ kind: 'wish', does });
  const panel = (key: PreviewPanelKey): SideDoes => ({ kind: 'panel', key });
  const door = prompts.find((p) => p.kind === 'door');
  const lift = prompts.find((p) => p.kind === 'lift');
  const lights = prompts.find((p) => p.kind === 'lights');
  const command = seat?.kind === 'command';
  const looks = command ? seat.camera : null;
  return [
    ...(door ? [
      once('door', t.door, 'ScDoorStd.png', 'preview.door', wish({ kind: 'door', part: door.part })),
      door.locked ? once('lock', t.unlock, 'AccessPanelLocked.png', 'preview.lock', wish({ kind: 'lock', part: door.part })) : once('lock', t.lock, 'AccessPanel.png', 'preview.lock', wish({ kind: 'lock', part: door.part })),
    ] : []),
    // The game has one button here, Lift, which opens the list of them.
    ...(lift ? lift.stops.map((stop, i): SideEntry => ({ ...once(`stop-${i}`, stop, 'ScLiftButtons.png', i < STOP_KEYS ? 'preview.stop' : null, wish({ kind: 'lift', part: lift.part, stop })), digit: (i + 1) % 10, on: stop === lift.at })) : []),
    // Its Door Remote is for a ship nearby, and there is none that it could be for.
    ...(command ? [
      once('headlight', t.headlight, CHAIR_PICTURE.command, 'preview.command.headlight', panel('headlight')),
      once('hullDoors', t.hullDoors, CHAIR_PICTURE.command, 'preview.command.closeHullDoors', panel('closeHullDoors')),
    ] : []),
    ...chairEntries(seat),
    ...(looks ? [
      once('cameraNext', t.next, 'ScCamera.png', 'preview.command.cameraNext', panel('cameraNext')),
      once('cameraBefore', t.previous, 'ScCamera.png', 'preview.command.cameraBefore', panel('cameraBefore')),
    ] : []),
    ...(looks !== null ? [once('camera', t.camera, 'ScCamera.png', 'preview.command.camera', panel('camera'))] : []),
    // From Dark and from Bright there is one step, to Dim.
    ...(lights?.brighter ? [once('brighter', lights.darker ? t.bright : t.dim, 'Light.png', 'preview.brighter', wish({ kind: 'lights', brighter: true }))] : []),
    ...(lights?.darker ? [once('darker', lights.brighter ? t.dark : t.dim, 'Light.png', 'preview.darker', wish({ kind: 'lights', brighter: false }))] : []),
    once('suitLight', suitLight ? t.lightOff : t.lightOn, 'c_VacSuitHelmet.png', 'preview.light', wish({ kind: 'light' })),
  ];
}

function chairEntries(seat: PreviewSeat | null): SideEntry[] {
  return (seat?.chair ?? []).flatMap((c): SideEntry[] => {
    const as = c.kind;
    if (!isChair(as)) return [];
    const on = seat?.kind === as;
    return [{ id: `as-${as}`, words: TEXT.preview.side.chair[as], picture: CHAIR_PICTURE[as], action: CHAIR_ACTION[as], on, why: on ? null : cannotText(c), does: { kind: 'become', as } }];
  });
}

/** What of a seat has to stay the same for what is held there to go on: the station, and what it shows. */
export const seatOf = (seat: PreviewSeat | null | undefined): string | null => (seat ? `${seat.station} ${seat.kind}` : null);

export interface SideDeps {
  readonly parent: HTMLElement;
  keymap(): readonly Binding[];
  /** Whether the key of `action` reaches it where they are now (preview-mode.ts leaves some out at a station). */
  hears(action: ActionId): boolean;
  /** A picture of the game's by its file; null when it can't be read, undefined when it is to be asked for again. */
  picture(file: string): Promise<GamePicture | null | undefined>;
  press(does: SideDoes): void;
}

export class SideButtons {
  private readonly root: HTMLElement;
  private readonly list: HTMLElement;
  private readonly pictures = new Map<string, Promise<string | null>>();
  private shown = '[]';
  private readonly entries = new Map<string, SideEntry>();

  constructor(private readonly d: SideDeps) {
    const root = document.createElement('div');
    root.className = 'preview-side';
    root.dataset.playControls = '';
    root.setAttribute('role', 'toolbar');
    root.setAttribute('aria-orientation', 'vertical');
    root.setAttribute('aria-label', TEXT.preview.side.title);
    root.hidden = true;
    root.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the ship
    root.addEventListener('keydown', (e) => this.key(e));
    this.list = document.createElement('div');
    root.append(this.list);
    this.root = root;
    d.parent.append(root);
  }

  /** They are seen all the time, and take the pointer while the cursor is free. */
  cursorFree(on: boolean): void {
    this.root.classList.toggle('free', on);
  }

  /** `seated`: the station whose keys go before Preview's own. */
  show(entries: readonly SideEntry[], seated: PreviewPanelKind | null = null): void {
    const said = entries.map((e) => [e, this.keyOf(e, seated)]);
    const what = JSON.stringify(said);
    if (what === this.shown) return;
    this.shown = what;
    this.root.hidden = entries.length === 0;
    const focused = document.activeElement instanceof HTMLElement && this.list.contains(document.activeElement) ? document.activeElement.dataset.side : undefined;
    this.entries.clear();
    const buttons = entries.map((e) => {
      this.entries.set(e.id, e);
      return this.button(e, this.keyOf(e, seated));
    });
    if (buttons[0]) (buttons.find((b) => b.dataset.side === focused) ?? buttons[0]).tabIndex = 0;
    this.list.replaceChildren(...buttons);
    if (focused !== undefined) buttons.find((b) => b.dataset.side === focused)?.focus();
  }

  end(): void {
    this.root.remove();
  }

  private button(e: SideEntry, keys: string): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.tabIndex = -1;
    b.dataset.side = e.id;
    if (e.on !== null) b.setAttribute('aria-pressed', String(e.on));
    b.setAttribute('aria-disabled', String(e.why !== null));
    b.title = e.why ?? '';
    const picture = document.createElement('img');
    picture.alt = '';
    void this.pictureOf(e.picture).then((url) => {
      if (url !== null) picture.src = url;
    });
    const words = document.createElement('span');
    words.textContent = e.words;
    const key = document.createElement('kbd');
    key.textContent = keys;
    b.append(picture, words, key);
    b.addEventListener('click', () => {
      const now = this.entries.get(e.id);
      if (now && now.why === null) this.d.press(now.does);
    });
    return b;
  }

  /** Its key, or none where the station they sit at has it for itself. */
  private keyOf({ action, digit }: SideEntry, seated: PreviewPanelKind | null): string {
    if (action === null || !this.d.hears(action)) return '';
    if (digit !== undefined) return String(digit);
    const row = this.d.keymap().find((b) => b.action === action && b.chords.length > 0);
    const chord = row?.chords[0];
    if (!row || !chord) return '';
    if (row.context === 'preview' && this.d.keymap().some((b) => b.context === seated && b.chords.some((c) => sameChord(c, chord)))) return '';
    return withKeys(`{key:${action}}`, [{ ...row, chords: [chord] }]);
  }

  private pictureOf(file: string): Promise<string | null> {
    let p = this.pictures.get(file);
    if (!p) {
      p = this.d.picture(file).then(
        (x) => {
          if (x === undefined) this.pictures.delete(file);
          return x ? urlOf(x) : null;
        },
        (e: unknown) => {
          console.warn(`the picture ${file} of a button could not be read`, e);
          return null;
        },
      );
      this.pictures.set(file, p);
    }
    return p;
  }

  /** The arrows go up and down the column. */
  private key(e: KeyboardEvent): void {
    const all = [...this.list.children] as HTMLButtonElement[];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const to = e.code === 'ArrowDown' ? at + 1 : e.code === 'ArrowUp' ? at - 1 : e.code === 'Home' ? 0 : e.code === 'End' ? all.length - 1 : null;
    if (to === null || !all.length) return;
    all[(to + all.length) % all.length]!.focus();
    e.preventDefault();
  }
}

function urlOf(p: GamePicture): string | null {
  const c = document.createElement('canvas');
  c.width = p.w;
  c.height = p.h;
  const to = c.getContext('2d');
  if (!to) return null;
  to.putImageData(new ImageData(new Uint8ClampedArray(p.px), p.w, p.h), 0, 0);
  return c.toDataURL();
}

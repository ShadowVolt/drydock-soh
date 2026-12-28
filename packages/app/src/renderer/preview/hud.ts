// SPDX-License-Identifier: MIT
// What Preview says over the view: what is in reach and its key, what just happened, and the choices and their
// keys. Words only (TEXT.preview, with the user's own keys by withKeys): the pointer is the walk's, so nothing here is clicked.
import type { PreviewChoices, PreviewEntered, PreviewFrame, PreviewPanelKind, PreviewPrompt, PreviewSaid } from '@drydock-soh/core-rs';
import { sameChord, withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { personLine } from './crew-list';
import { BEHIND_FT, BEHIND_FT_S } from './leaving';

export interface HudDeps {
  /** The view's element, which holds it. */
  readonly parent: HTMLElement;
  keymap(): readonly Binding[];
  /** A part's name as the rest of the page has it. */
  name(part: number): string;
}

/** One line: words with `{key:<action>}` in them, and after them what comes from the design, which is never read for keys. */
interface Line {
  readonly text: string;
  readonly plain?: string;
  /** A lift's stops, below its first line: each begins with the digit that chooses it. */
  readonly stops?: readonly string[];
}
/** A line of `said`, and the ship's time when it goes. */
interface Lasting {
  readonly text: string;
  /** It is about where the ship is, and goes when that changes. */
  readonly here: boolean;
  until: number;
}

/** The first lines go after this much of the ship's time, or once there is light. */
const FIRST_LINES_MS = 30_000;
/** A line of what happened stays long enough to be read while walking: a while to notice it, and so much a letter. */
const NOTICE_MS = 2_500;
const LETTER_MS = 50;
const MOST_SAID = 4;
/** A lift's stops with a digit of their own. */
const STOP_KEYS = 10;
/** The circle on the one who is looked down on (AuGLEffects::RenderLocation, OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:1689-1776), as shares of the view's height: a dot, and a ring that grows in 8 steps of 100 ms. The game's blue for good health: nothing hurts here. */
const DOT_SHARE = 0.01;
const RING_SHARE = 0.055;
const RING_MS = 800;
const CIRCLE_COLOR = 'rgb(51 128 230)';
/** The body's up, along the ship's, under which one adrift is told the key that levels: 10 degrees off. */
const TILTED_UP = Math.cos((10 * Math.PI) / 180);

/** Faster than this the way a lift key asks, in ft/s, and the drive is answering it. */
const LIFTS_FT_S = 0.5;

/** `frame.now` is the clock of every line that goes by itself, so none goes while the ship stands still. */
export class Hud {
  private root: HTMLElement | null = null;
  private readonly boxes = new Map<string, HTMLElement>();
  /** What each box shows, so that a frame that changes nothing touches nothing. */
  private readonly shown = new Map<string, string>();
  private choices: PreviewChoices | null = null;
  private frame: PreviewFrame | null = null;
  private startedAt = 0;
  /** What the first line says of where the walk began: worked out when shown, as its keys go by the set in use. */
  private entered: PreviewEntered | null = null;
  /** The walk began outside: what the first line says of it, and goes when they are aboard. */
  private beganOutside = false;
  private noHull = false;
  private slowSaid = false;
  private changedBy: 'user' | 'claude' | null = null;
  private stands = false;
  private free: 'toggled' | 'held' | null = null;
  /** A window of orders is open, which has Enter; and the browser waits for a click before the mouse looks. */
  private window = false;
  private clickToLook = false;
  /** The room the bottom row takes, told to what stands above it. */
  private watched: ResizeObserver | null = null;
  private said: Lasting[] = [];
  private circle: HTMLElement | null = null;
  private screenOn = true;
  /** How far off one outside was in the frame before, and that frame's time; null aboard. */
  private off: { readonly far: number; readonly now: number } | null = null;
  private behindSaid = false;

  constructor(protected readonly d: HudDeps) {}

  /** The first line says that the ship has no power, with the keys of the power and of the suit's light; the next where the walk began: outside, or elsewhere than in the view when they asked for its place (`fromView`). */
  begin(entered: PreviewEntered, choices: PreviewChoices, fromView = true): void {
    const root = document.createElement('div');
    root.className = 'preview-hud';
    const aim = document.createElement('i');
    aim.className = 'aim';
    root.append(aim);
    for (const name of ['top', 'reach', 'said', 'foot', 'paused']) {
      const box = document.createElement('div');
      box.className = name;
      this.boxes.set(name, box);
      root.append(box);
    }
    this.boxes.get('said')!.setAttribute('role', 'status');
    this.root = root;
    this.d.parent.append(root);
    // The chat stands between the lines at the top and those at the bottom left (index.html).
    // The row wraps to more lines in a narrow view: the lines, the list and the windows end above it (index.html).
    const foot = this.boxes.get('foot')!;
    if (typeof ResizeObserver !== 'undefined') {
      const [top, notices] = [this.boxes.get('top')!, this.boxes.get('said')!];
      const room = (el: HTMLElement): string => `${el.offsetHeight === 0 ? 0 : el.offsetHeight + 8}px`;
      this.watched = new ResizeObserver(() => {
        this.d.parent.style.setProperty('--preview-foot', `${foot.offsetHeight + 24}px`);
        this.d.parent.style.setProperty('--preview-top', room(top));
        this.d.parent.style.setProperty('--preview-said', room(notices));
      });
      for (const el of [foot, top, notices]) this.watched.observe(el);
    }
    this.choices = choices;
    this.noHull = entered.noHull;
    this.startedAt = entered.frame.now;
    this.beganOutside = entered.began === 'outside';
    this.entered = fromView || this.beganOutside ? entered : null;
  }

  /** The prompts now, and a line for each of `said`. */
  follow(frame: PreviewFrame): void {
    if (this.frame && this.frame.setting !== frame.setting) {
      this.said = this.said.filter((l) => !l.here);
      // What is said of a start outside goes by where the ship was: afloat there, and not on the ground.
      if (this.beganOutside) this.entered = null;
    }
    this.frame = frame;
    this.watchBehind(frame);
    for (const s of frame.said) this.say(saidText(s, (t) => withKeys(t, this.d.keymap())), frame.now, s.kind === 'leftShip' || s.kind === 'weightless' || s.kind === 'lifeSupportEmpty' || s.kind === 'lifeSupportOut' || s.kind === 'noGround' || s.kind === 'noRoom' || s.kind === 'heldUp' || s.kind === 'noAir');
    this.said = this.said.filter((l) => l.until > frame.now);
    this.draw();
  }

  /** What is in reach now, for the keys that go by it. */
  get prompts(): readonly PreviewPrompt[] {
    return this.frame?.prompts ?? [];
  }

  chosen(choices: PreviewChoices): void {
    if (choices.keys !== this.choices?.keys) this.shown.clear(); // the same words name other keys
    this.choices = choices;
    this.draw();
  }

  /** The ship stands still until a click or a key (TEXT.preview.paused), or goes on. */
  paused(on: boolean): void {
    this.stands = on;
    this.shown.clear(); // the keys may have been changed in the settings meanwhile
    this.draw();
  }

  /** The cursor was let go while the ship runs on, for good or while a key is held, or taken back. */
  cursorFree(how: 'toggled' | 'held' | null): void {
    this.free = how;
    this.draw();
  }

  /** What stands over the view that the words go by: a window of orders, and a pointer the browser wouldn't give yet. */
  overView(window: boolean, clickToLook: boolean): void {
    if (window === this.window && clickToLook === this.clickToLook) return;
    this.window = window;
    this.clickToLook = clickToLook;
    this.draw();
  }

  /** The design was changed while the ship runs as it was (TEXT.preview.changed): the line stays until they start again or leave, or the design is as it was (null). */
  designChanged(by: 'user' | 'claude' | null): void {
    this.changedBy = by;
    this.draw();
  }

  /** The walk is slower than the game's, for want of pictures: said once a run. */
  slow(): void {
    if (this.slowSaid || !this.frame) return;
    this.slowSaid = true;
    this.say(TEXT.preview.said.slow, this.frame.now);
    this.draw();
  }

  // ------------------------------------------------------------ flying, the view from above and the screen (F4)

  /** Screen elements on or off (the game's Shift+Esc). The line of a ship that stands still stays. */
  screen(on: boolean): void {
    this.screenOn = on;
    this.showScreen();
  }

  private showScreen(): void {
    for (const el of this.root?.children ?? []) {
      if (el instanceof HTMLElement && el.className !== 'paused') el.style.visibility = this.screenOn ? '' : 'hidden';
    }
    const aim = this.root?.querySelector<HTMLElement>('.aim');
    // From above the game draws the circle in place of the crosshair (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:2256-2317).
    if (aim && this.choices?.view === 'above') aim.style.visibility = 'hidden';
  }

  /** Where the circle goes: `at` as shares of the view's width and height from its top left, in a view `high` px tall. null: none. */
  locate(at: readonly [number, number] | null, high: number): void {
    if (!at || !this.root) {
      this.circle?.remove();
      this.circle = null;
      return;
    }
    if (!this.circle) {
      const circle = document.createElement('div');
      circle.className = 'located';
      circle.style.cssText = 'position: absolute; width: 0; height: 0';
      const round = (): HTMLElement => {
        const i = document.createElement('i');
        i.style.cssText = 'position: absolute; transform: translate(-50%, -50%); border-radius: 50%';
        circle.append(i);
        return i;
      };
      round().style.background = CIRCLE_COLOR;
      const ring = round();
      // `scale` grows about the box's corner, which `translate` has put half its size up and left of the dot.
      ring.style.transformOrigin = '0 0';
      ring.style.border = `2px solid ${CIRCLE_COLOR}`;
      ring.animate?.([{ scale: 0.1 }, { scale: 1 }], { duration: RING_MS, iterations: Infinity, easing: 'steps(8, jump-none)' });
      this.circle = circle;
      this.root.append(circle);
      this.showScreen();
    }
    const [dot, ring] = this.circle.children as unknown as [HTMLElement, HTMLElement];
    this.circle.style.left = `${at[0] * 100}%`;
    this.circle.style.top = `${at[1] * 100}%`;
    dot.style.width = dot.style.height = `${DOT_SHARE * high}px`;
    ring.style.width = ring.style.height = `${RING_SHARE * high}px`;
  }

  /** Says once that the ship is going off without them. */
  private watchBehind(f: PreviewFrame): void {
    if (f.parent !== 'world') {
      this.off = null;
      this.behindSaid = false;
      return;
    }
    const far = Math.hypot(f.body[3]!, f.body[7]!, f.body[11]!);
    const was = this.off;
    this.off = { far, now: f.now };
    if (this.behindSaid || !was || f.now <= was.now || far < BEHIND_FT) return;
    const ship = Math.hypot(f.flying.speed[0]!, f.flying.speed[1]!, f.flying.speed[2]!);
    if (ship < BEHIND_FT_S || ((far - was.far) * 1000) / (f.now - was.now) < Math.max(BEHIND_FT_S, ship / 2)) return;
    this.behindSaid = true;
    this.say(withKeys(TEXT.preview.leftBehind, this.d.keymap()), f.now);
  }

  /** Which way the user holds the helm's lift keys (SeatedHands.lift). */
  lift = 0;

  /** What stands at the top about the flight: the hull's stress, and at the helm why the ship doesn't answer: its drive hasn't worked yet, its moorings, or a drive on Hold. */
  private flightLines(f: PreviewFrame): Line[] {
    const t = TEXT.preview;
    const { warns, hits, held } = f.flying;
    const out: Line[] = warns ? [{ text: `${t.strain[warns]} ${t.strain.counted(hits)}` }] : [];
    // On the ground nothing holds a cold ship: it stands there. In the water it is held as in the air (rust: flight.rs held_at_start).
    if (held && f.setting !== 'ground' && f.stations.seat?.kind === 'helm') out.push({ text: t.held });
    if (f.stations.seat?.kind === 'helm') {
      if (f.flying.moored) out.push({ text: t.moored });
      if ('onHold' in f.flying && f.flying.onHold === true) out.push({ text: t.onHold });
      // The crew turn the drive off as they land. A frame says only whether the drive leaves its trail (it is on and works), so
      // the line stands while a lift key is held and the ship doesn't go that way.
      else if (this.lift !== 0 && f.power && !f.flying.moored && !f.flying.trail && !(f.flying.tunnel > 0) && f.flying.speed[2]! * this.lift <= LIFTS_FT_S) {
        out.push({ text: withKeys(t.driveOff, this.d.keymap()) });
      }
    }
    return out;
  }

  /** News of the fight, and of a key that did nothing: among what just happened. What the crew say is the chat's (chat.ts). */
  heard(text: string): void {
    if (!this.frame) return;
    this.say(text, this.frame.now);
    this.draw();
  }

  /** They asked for their own character, and none is chosen yet. */
  noCharacter(): void {
    if (this.frame) this.say(TEXT.preview.said.noCharacter, this.frame.now);
    this.draw();
  }

  /** Takes it all away. It is called after a `begin` that failed too, and must not throw. */
  end(): void {
    this.watched?.disconnect();
    this.watched = null;
    for (const name of ['--preview-foot', '--preview-top', '--preview-said']) this.d.parent.style?.removeProperty?.(name);
    this.root?.remove();
    this.root = null;
    this.boxes.clear();
  }

  /** Said again while it is still there, a line stays longer and isn't doubled. */
  private say(text: string | null, now: number, here = false): void {
    if (text === null) return;
    const until = now + NOTICE_MS + text.length * LETTER_MS;
    const there = this.said.find((l) => l.text === text);
    if (there) there.until = until;
    else this.said = [...this.said, { text, here, until }].slice(-MOST_SAID);
  }

  private draw(): void {
    const t = TEXT.preview;
    const f = this.frame;
    const c = this.choices;
    if (!f || !c) return;
    const first = f.now - this.startedAt < FIRST_LINES_MS;
    const top: (Line & { cls?: string })[] = [];
    if (first && !f.power && !c.powerOn && f.light === null) top.push({ text: t.cold });
    if (first && this.noHull && f.parent === 'ship') top.push({ text: t.noHull });
    const began = first && this.entered ? beganText(this.entered, this.d.name) : null;
    if (began !== null && (!this.beganOutside || f.parent === 'world')) top.push(began);
    top.push(...this.flightLines(f));
    if (this.changedBy) top.push({ text: t.changed[this.changedBy], cls: `changed ${this.changedBy}` });
    if (!this.free && this.clickToLook) top.push({ text: t.clickToLook });
    // The person in the crosshair stands above what is in reach.
    const person: Line[] = f.person ? [{ text: '', plain: personLine(f.person, this.d.name) }] : [];
    const seat = f.stations.seat;
    this.lines('top', top);
    // What of the ship the turret's shot would hit, where the red cross is.
    const stopped = f.stations.stopped;
    const blocked: Line[] = typeof stopped === 'number' ? [{ text: '', plain: t.seat.blocked(this.d.name(stopped)) }] : [];
    this.lines('reach', this.stands || this.free ? [] : [...person, ...blocked, ...promptLines(f.prompts)]);
    this.lines('said', this.said.map((l) => ({ text: '', plain: l.text })));
    this.lines('paused', this.stands ? [{ text: t.paused }] : []);
    this.foot(c, f.setting, f.gearDown, f.parent === 'world', seat?.kind ?? null, tiltedAdrift(f));
    this.showScreen();
  }

  private lines(name: string, lines: readonly (Line & { cls?: string })[]): void {
    this.fill(name, JSON.stringify(lines), () =>
      lines.map((l) => {
        const p = document.createElement('p');
        if (l.cls) p.className = l.cls;
        p.append(...this.words(l));
        for (const stop of l.stops ?? []) {
          const [, digit = '', rest = stop] = /^(\d)(:.*)$/s.exec(stop) ?? [];
          p.append(document.createElement('br'), ...(digit ? [keyOf(digit)] : []), rest);
        }
        return p;
      }),
    );
  }

  /** The choices with their keys, those that are Drydock's own first. The game's are left out while they are where the game has them: whoever plays knows those. */
  private foot(c: PreviewChoices, setting: PreviewFrame['setting'], gearDown: boolean | null, outside: boolean, seated: PreviewPanelKind | null, tilted: boolean): void {
    const t = TEXT.preview;
    const items: Line[] = [
      { text: `${t.foot.setting} ${t.setting[setting]}` },
      { text: `${t.foot.power} ${c.powerOn ? t.power.on : t.power.off}` },
      // The key works on a ship without gear too, and says so; here it would only take room.
      ...(gearDown === null ? [] : [{ text: `${t.foot.gear} ${gearDown ? t.gear.down : t.gear.up}` }]),
      { text: `${t.foot.body} ${t.body[c.body === null ? 'default' : 'mine']}` },
      { text: `${t.foot.keys} ${t.keys[c.keys]}` },
      { text: t.foot.crew },
      { text: t.foot.fight },
      { text: t.foot.tune },
      ...(!this.free ? [{ text: t.foot.freeCursor }] : this.window ? [{ text: t.foot.takeCursorWindow }] : this.free === 'toggled' ? [{ text: t.foot.takeCursor }] : []),
      ...(tilted ? [{ text: t.foot.level }] : []),
      { text: outside ? t.foot.againInside : t.foot.again },
      { text: t.foot.leaveHere },
      { text: t.foot.leave },
      { text: t.foot.list },
      ...[`${t.foot.view} ${t.view[c.view]}`, c.view === 'above' ? t.foot.down : t.foot.above, t.foot.light, t.foot.brighter, t.foot.darker, t.foot.mission, t.foot.units]
        .filter((text) => this.d.keymap().some((b) => b.usersOwn && b.context === 'preview' && text.includes(`{key:${b.action}}`)))
        .map((text) => ({ text })),
    ];
    // A key the station before them has isn't a choice while they sit there.
    const station = this.d.keymap().filter((b) => b.context === seated).flatMap((b) => b.chords);
    const free = items.filter((i) => {
      const action = /\{key:([A-Za-z.]+)\}/.exec(i.text)?.[1];
      const chords = this.d.keymap().find((b) => b.action === action && b.context === 'preview')?.chords ?? [];
      return !chords.length || !chords.every((c) => station.some((s) => sameChord(c, s)));
    });
    this.fill('foot', JSON.stringify(free), () => {
      const keys = document.createElement('p');
      for (const i of free) {
        const span = document.createElement('span');
        span.append(...this.words(i, true));
        keys.append(span);
      }
      return [keys];
    });
  }

  private fill(name: string, what: string, make: () => HTMLElement[]): void {
    const box = this.boxes.get(name);
    if (!box || this.shown.get(name) === what) return;
    this.shown.set(name, what);
    box.replaceChildren(...make());
  }

  /** The line's words, each key set apart so that it is what the eye finds first. */
  private words(l: Line, short = false): (string | HTMLElement)[] {
    // The row along the bottom has room for one key each: Enter alone, not the numpad's too.
    const keymap = short ? this.d.keymap().map((b) => ({ ...b, chords: b.chords.slice(0, 1) })) : this.d.keymap();
    const out = l.text.split(/(\{key:[A-Za-z.]+\})/).map((part, i) => {
      if (i % 2 === 0) return part;
      return keyOf(withKeys(part, keymap));
    });
    return l.plain === undefined ? out : [...out, l.plain];
  }
}

function keyOf(text: string): HTMLElement {
  const key = document.createElement('kbd');
  key.textContent = text;
  return key;
}

function tiltedAdrift(f: PreviewFrame): boolean {
  return f.parent === 'world' && f.setting === 'space' && f.body[10]! < TILTED_UP;
}

function beganText(e: PreviewEntered, name: (part: number) => string): Line | null {
  const t = TEXT.preview.began;
  if (e.began === 'outside') {
    return e.frame.setting === 'air' ? null : { text: t.outside };
  }
  if (e.began === 'lookedInto') return null;
  if (e.beganPart === null) return null;
  if (e.began === 'station') return { text: '', plain: t.station(name(e.beganPart)) };
  return e.began === 'firstRoom' ? { text: '', plain: t.firstRoom(TEXT.preview.said.otherRoom(e.frame.room ?? '')) } : null;
}

/** The first door alone, as its key means that one (wishes.ts). */
function promptLines(prompts: readonly PreviewPrompt[]): Line[] {
  const t = TEXT.preview.prompt;
  const out: Line[] = [];
  let door = false;
  for (const p of prompts) {
    switch (p.kind) {
      case 'ladder':
        out.push({ text: t.ladder });
        break;
      case 'onLadder':
        out.push({ text: t.onLadder });
        break;
      case 'station':
        out.push({ text: t.station });
        break;
      case 'door':
        if (door) break;
        door = true;
        if (p.jammed) out.push({ text: t.jammed });
        else {
          out.push({ text: p.lift !== null && !p.open ? (p.byUse ? t.callLift : t.callLiftSwitch) : p.byUse ? (p.open ? t.doorOpen : t.doorClosed) : p.open ? t.doorOpenSwitch : t.doorClosedSwitch });
          if (p.locked) out.push({ text: t.locked });
        }
        break;
      case 'lift': {
        // The digit is the key that chooses it (wishes.ts stopOf): 0 for the tenth.
        const stops = p.stops.slice(0, STOP_KEYS).map((s, i) => t.stop((i + 1) % 10, s, s === p.at));
        if (p.stops.length > STOP_KEYS) stops.push(t.moreStops(p.stops.length - STOP_KEYS));
        out.push({ text: t.chooseStop, stops });
        break;
      }
      case 'lights':
        break; // the bar has it (play/bar.ts)
    }
  }
  return out;
}

/** What is said of `s`, `keys` putting in the user's own; null where they see it happen. */
function saidText(s: PreviewSaid, keys: (text: string) => string): string | null {
  const t = TEXT.preview.said;
  switch (s.kind) {
    case 'door':
      switch (s.what) {
        case 'unjammed':
          return t.unjammed;
        case 'heldOpen':
          return t.heldOpen;
        case 'locked':
          return t.doorLocked;
        case 'willNotOpen':
          return t.willNotOpen;
        case 'willNotClose':
          return t.willNotClose;
        case 'opened':
        case 'closed':
        case 'noSuchDoor':
          return null;
      }
      return null;
    case 'lock':
      return s.locked === null ? t.noLock : s.locked ? t.locked : t.unlocked;
    case 'lift':
      switch (s.what) {
        case 'waits':
          return t.liftComing;
        case 'noDoorAtStop':
          return t.liftNoDoor;
        case 'doorStuck':
          return t.liftStuck;
        case 'doorBlocked':
          return t.liftBlocked;
        case 'broken':
          return t.liftBroken;
        case 'there':
        case 'moved':
        case 'opened':
          return null;
      }
      return null;
    case 'leftShip': {
      const out = keys(t.leftShip);
      if (s.outsideHull === null) return out;
      const room = t.room(s.outsideHull); // the room's name is never read for keys
      return `${out} ${s.hullVoid === null ? t.outsideHull(room) : t.inHullVoid(room, s.hullVoid)}`;
    }
    case 'backAboard':
      return t.backAboard;
    case 'ladderBlocked':
      return t.ladderBlocked;
    case 'weightless':
      return s.room === null ? keys(t.weightless) : t.weightlessIn(t.room(s.room));
    case 'lifeSupportEmpty':
      return t.lifeSupportEmpty;
    case 'lifeSupportOut':
      return t.lifeSupportOut;
    case 'noGround':
      return t.noGround;
    case 'noRoom':
      return t.noRoom(TEXT.preview.setting[s.asked].toLowerCase(), TEXT.preview.setting[s.now].toLowerCase());
    case 'noAir':
      return t.noAir;
    case 'gear':
      return s.down === null ? t.noGear : null; // the row at the bottom has it, as the picture has
    case 'heldUp':
      return t.heldUp;
    case 'hardHit':
      return t.hardHit;
    case 'stationNotYet':
      return t.stationNotYet;
    case 'roomsOverlap':
      return t.roomsOverlap(t.room(s.rooms[0]), t.otherRoom(s.rooms[1]));
  }
}

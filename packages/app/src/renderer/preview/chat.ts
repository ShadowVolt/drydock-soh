// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// What the crew and the ship say on the Crew channel, at the top left of the view: each line for ten seconds, the last ten of them, as
// the game lays them over its view (RenderCommMessages and DecayMessage, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:9007-9153,
// audesignerview.h:437-466). While the cursor is free all that was said stands there with its time, to scroll back in, as in the
// game's comm window (src/lib/client/communications/aucommdialog.cpp:344-385).
//
// Otherwise than the game: a line said again at once by the same one is counted and not repeated; the key hides and shows, where the
// game's goes through four strengths; there is no typing, as nobody would answer.
import { TEXT } from '../../shared/text';

/** Seconds on the screen and how many at once (OnScreenMessages/Total NumberOfMessages, audesignerview.cpp:1970). */
const SHOWS_MS = 10_000;
const MOST_SHOWN = 10;
/** Kept to scroll back in. */
const MOST_KEPT = 500;
/** Nearer the end than this, in px, the list stays at its end as lines come. */
const AT_END_PX = 8;

interface Said {
  readonly who: string;
  readonly text: string;
  /** On the user's clock, as the game writes it. */
  readonly clock: string;
  times: number;
  /** The ship's time when it goes from the view. */
  until: number;
}

const clockNow = (): string => new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });

export class Chat {
  private root: HTMLElement | null = null;
  private list: HTMLElement | null = null;
  private readonly lines: Said[] = [];
  private now = 0;
  private free = false;
  private on = true;
  private screenOn = true;
  /** What is drawn, so that a picture that changes nothing touches nothing. */
  private drawn = '';

  constructor(private readonly d: { /** The view's element, which holds it. */ readonly parent: HTMLElement }) {}

  /** Whether the user has it on. */
  get shown(): boolean {
    return this.on;
  }

  begin(on: boolean): void {
    this.on = on;
    const root = document.createElement('div');
    root.className = 'preview-chat';
    root.dataset.playControls = '';
    const list = document.createElement('div');
    list.className = 'lines';
    list.setAttribute('role', 'log');
    list.setAttribute('aria-label', TEXT.preview.chat.title);
    root.append(list);
    this.root = root;
    this.list = list;
    this.d.parent.append(root);
    this.draw();
  }

  /** `now`: the ship's time, by which lines go. None goes while the ship stands still. */
  tick(now: number): void {
    this.now = now;
    this.draw();
  }

  say(who: string, text: string): void {
    const last = this.lines.at(-1);
    const until = this.now + SHOWS_MS;
    if (last && last.who === who && last.text === text) {
      last.times += 1;
      last.until = until;
    } else {
      this.lines.push({ who, text, clock: clockNow(), times: 1, until });
      if (this.lines.length > MOST_KEPT) this.lines.shift();
    }
    this.draw();
  }

  /** The user turned it off or on. */
  toggle(): boolean {
    this.on = !this.on;
    this.draw();
    return this.on;
  }

  /** The screen's elements are off or on (the game's Shift+Esc). */
  screen(on: boolean): void {
    this.screenOn = on;
    this.draw();
  }

  cursorFree(on: boolean): void {
    this.free = on;
    this.draw();
  }

  end(): void {
    this.root?.remove();
    this.root = this.list = null;
  }

  private draw(): void {
    const { root, list } = this;
    if (!root || !list) return;
    const all = this.free;
    const lines = all ? this.lines : this.lines.filter((l) => l.until > this.now).slice(-MOST_SHOWN);
    root.hidden = !this.on || !this.screenOn || lines.length === 0;
    root.classList.toggle('free', all);
    const what = JSON.stringify([all, lines.map((l) => [l.clock, l.who, l.text, l.times])]);
    if (what === this.drawn) return;
    const wasAll = this.drawn.startsWith('[true');
    this.drawn = what;
    // One who has scrolled back stays where they read.
    const atEnd = !all || !wasAll || list.scrollTop + list.clientHeight >= list.scrollHeight - AT_END_PX;
    const at = list.scrollTop;
    list.replaceChildren(
      ...lines.map((l) => {
        const p = document.createElement('p');
        if (all) {
          const time = document.createElement('time');
          time.textContent = l.clock;
          p.append(time, ' ');
        }
        p.append(TEXT.preview.chat.line(l.who, l.text, l.times));
        return p;
      }),
    );
    list.scrollTop = atEnd ? list.scrollHeight : at;
  }
}

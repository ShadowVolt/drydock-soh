// SPDX-License-Identifier: MIT
// How much of the planets this machine draws (core-rs/rust/src/preview/PLANET.md, The three levels). Numbers and choices only; who asks for which is in the table there.

import type { CloudChoice, PlanetChoice, PlanetLevel } from '../../shared/ipc';
export type { CloudChoice, PlanetChoice, PlanetLevel };

/** The clouds' march, by the screen's width and height (AuGlobal::CloudVolumeScale: 50 by default, 25 is its least). */
export const CLOUD_DIVISOR: Readonly<Record<Exclude<PlanetLevel, 'simple'>, number>> = Object.freeze({ full: 2, medium: 4 });

/** What a picture gets. At `simple` the clouds are the old ones. */
export interface Drawn {
  readonly planets: PlanetLevel;
  readonly clouds: CloudChoice;
}
/**
 * The steps of `auto`, from the top. With the new clouds they first get coarser and lose their shadow, with the ground's bumps; then they give way to the old ones, and the second air with them, some 3 to 4 ms of 9 on an RTX 2070 at 2560 x 1400. The haze and
 * the stage go last. Who has the old ones has no step for clouds.
 */
const STEPS: Readonly<Record<CloudChoice, readonly Drawn[]>> = Object.freeze({
  new: [{ planets: 'full', clouds: 'new' }, { planets: 'medium', clouds: 'new' }, { planets: 'medium', clouds: 'old' }, { planets: 'simple', clouds: 'old' }],
  old: [{ planets: 'full', clouds: 'old' }, { planets: 'medium', clouds: 'old' }, { planets: 'simple', clouds: 'old' }],
});

/** What the first picture of a run gets. */
export const firstDrawn = (planets: PlanetChoice, clouds: CloudChoice): Drawn => (planets === 'auto' ? STEPS[clouds][0]! : { planets, clouds: planets === 'simple' ? 'old' : clouds });

/** Which shaders a picture is drawn with: `simple` has no stage, and with one it goes by the clouds. Full and medium have the same. */
export type DrawnKind = 'simple' | CloudChoice;
export const kindOf = (d: Drawn): DrawnKind => (d.planets === 'simple' ? 'simple' : d.clouds);

/** Nothing is judged for so long after a beginning, a pause or a step down, ms: shaders are built then, and the ground comes in. */
const SETTLE_MS = 2_000;
/** A picture after a longer time says that the window was away, not that it was slow. */
const AWAY_MS = 2_000;
/** One picture counts for no more than this: a hitch isn't slowness. */
const MOST_MS = 100;
/** A screen that has shown two pictures this near to each other can do 60 a second or so; else it may be one of 30, whose pictures come every 33 ms at their best. */
const QUICK_MS = 20;
/** What a picture may take, ms: 50 a second on a quick screen, 28 on a slow one. What the card alone may take is less than that screen's own time from picture to picture. */
const GOAL = Object.freeze({ quick: 20, slow: 36 });
const CARD_GOAL = Object.freeze({ quick: 20, slow: 30 });
/** So many ms over that, all pictures together and not made good in between, bring a step down: a second at 30 a second, four at 45. */
const OVER_MS = 400;

/** The shortest time this page has seen between two pictures: how quick its screen is. It is kept from run to run, for a card that is slow from the first picture on would pass its screen off as one of 30 a second. */
export interface Screen {
  quickest: number;
}
export const SCREEN: Screen = { quickest: Infinity };

/**
 * Which level the next picture has. By the time between pictures and the card's own for the planets: a step down once they have been over their goal for long enough, and never up again until another choice is made, or it would go to and fro. The first pictures,
 * a pause and another start don't count.
 */
export class LevelKeeper {
  private step = 0;
  private planets: PlanetChoice | null = null;
  private clouds: CloudChoice | null = null;
  /** The picture before, and from when on they are judged; null for a new beginning. */
  private last: number | null = null;
  private from = 0;
  private over = 0;

  constructor(private readonly screen: Screen = { quickest: Infinity }) {}

  /** While nothing is drawn yet and the page only waits: its pictures come as quickly as the screen has them. */
  waits(t: number): void {
    const period = this.last === null ? 0 : t - this.last;
    this.last = t;
    if (period > 0) this.screen.quickest = Math.min(this.screen.quickest, period);
  }

  /** `t`: the picture's own time (requestAnimationFrame's), ms. `card`: what the card took for the planets of a picture before, ms; null where there is no new answer. */
  next(t: number, planets: PlanetChoice, clouds: CloudChoice, card: number | null = null): Drawn {
    if (planets !== this.planets || clouds !== this.clouds) {
      this.planets = planets;
      this.clouds = clouds;
      this.step = 0;
      this.settle(t);
    }
    if (planets !== 'auto') return { planets, clouds: planets === 'simple' ? 'old' : clouds };
    const steps = STEPS[clouds];
    const now = steps[this.step]!;
    const period = this.last === null ? Infinity : t - this.last;
    this.last = t;
    if (this.step === steps.length - 1) return now;
    if (period > AWAY_MS) {
      this.settle(t);
      return now;
    }
    if (period <= 0) return now; // drawn twice in one picture
    this.screen.quickest = Math.min(this.screen.quickest, period);
    if (t < this.from) return now;
    const screen = this.screen.quickest < QUICK_MS ? 'quick' : 'slow';
    const over = Math.max(Math.min(period, MOST_MS) - GOAL[screen], card === null ? -Infinity : Math.min(card, MOST_MS) - CARD_GOAL[screen]);
    this.over = Math.max(0, this.over + over);
    if (this.over <= OVER_MS) return now;
    this.step++;
    this.settle(t);
    return steps[this.step]!;
  }

  /** The picture didn't get what `next` said, as its shaders are still being built: how it goes says nothing of that step, nor of the first pictures after it. */
  held(t: number): void {
    this.settle(t);
  }

  /** Time has passed that says nothing of how fast pictures come. */
  skip(): void {
    this.last = null;
  }

  private settle(t: number): void {
    this.from = t + SETTLE_MS;
    this.over = 0;
  }
}

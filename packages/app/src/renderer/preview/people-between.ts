// SPDX-License-Identifier: MIT
// People between their ticks. The crew have a clock of 33 ms and are drawn one tick of it behind the eye, so that a picture always lies between two moments there are; the user's own
// body comes with each frame and is drawn at the eye's moment. No three.js here: people.ts mixes places and bones by `share`.
import type { PreviewFrame, PreviewPeople } from '@drydock-soh/core-rs';
import { PREVIEW_CREW_TICK_MS } from '../../shared/preview-protocol';

/** A picture's people: from `a` to `b` by `share`, 0 to 1. One with `b.jumped` stands at `a` until the share is 1. */
export interface PeopleMoment {
  readonly a: PreviewPeople;
  readonly b: PreviewPeople;
  readonly share: number;
}

/** The moments known of some people, oldest first. */
class Way {
  private known: PreviewPeople[] = [];

  take(p: PreviewPeople): void {
    const last = this.known.at(-1);
    if (last && p.now < last.now) return;
    if (last && p.now === last.now) this.known.pop(); // the same moment anew: another body was chosen
    this.known.push(p);
  }

  at(moment: number): PeopleMoment | null {
    while (this.known.length > 1 && this.known[1]!.now <= moment) this.known.shift();
    const a = this.known[0];
    if (!a) return null;
    const b = this.known[1];
    return b ? { a, b, share: Math.max(0, (moment - a.now) / (b.now - a.now)) } : { a, b: a, share: 0 };
  }

  clear(): void {
    this.known = [];
  }
}

export class PeopleBetween {
  private readonly crewWay = new Way();
  private readonly yourWay = new Way();

  take(frame: PreviewFrame): void {
    // Another start: the places before it are of another world's frame.
    if (frame.world) this.clear();
    for (const p of frame.crew) this.crewWay.take(p);
    if (frame.you) this.yourWay.take(frame.you);
    else this.yourWay.clear();
  }

  private clear(): void {
    this.crewWay.clear();
    this.yourWay.clear();
  }

  /** `moment`: the eye's (Between.moment). */
  crew(moment: number): PeopleMoment | null {
    return this.crewWay.at(moment - PREVIEW_CREW_TICK_MS);
  }
  you(moment: number): PeopleMoment | null {
    return this.yourWay.at(moment);
  }
}

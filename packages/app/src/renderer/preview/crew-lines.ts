// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// What one of the crew, or the ship itself, says on the Crew channel, in the game's sentences (TEXT.preview.says), from the facts the core gives
// (ops.ts PreviewLine).
import type { PreviewBound, PreviewLine, PreviewPerson, PreviewWorld } from '@drydock-soh/core-rs';
import { TEXT } from '../../shared/text';
import { orderText } from './mission-window';
import { personName } from './unit-window';

/** Whether every one whom `line` names is among `people`. */
export function knowsAll(line: PreviewLine, people: readonly PreviewPerson[]): boolean {
  // The ship's own lines name nobody aboard.
  const named = [line.who, ...(line.what.kind === 'reads' ? [line.what.pilot, line.what.navigator] : [])];
  return named.every((who) => who === null || people.some((p) => p.who === who));
}

/** Who says it, and what. `ship`: what the ship is called. */
export function lineOf(line: PreviewLine, people: readonly PreviewPerson[], world: PreviewWorld | null, ship: string): { readonly who: string; readonly text: string } {
  const t = TEXT.preview.says;
  const person = (who: number | null): PreviewPerson | undefined => people.find((p) => p.who === who);
  const named = (who: number | null, else_: string): string => {
    const p = person(who);
    return p ? p.called : else_;
  };
  const bound = (b: PreviewBound): string => (b.kind === 'star' ? world?.stars[b.which] : world?.globes[b.which])?.name ?? '';
  const speaker = person(line.who);
  const said = (text: string): { who: string; text: string } => ({ who: line.who === null ? ship : speaker ? personName(speaker) : '', text });
  const w = line.what;
  switch (w.kind) {
    case 'answers': {
      const role = speaker?.role ?? 'crew';
      const answer = t.answers[role][w.order];
      return said(typeof answer === 'function' ? answer(w.many, w.room ?? '') : answer);
    }
    case 'reads': {
      const pilot = named(w.pilot, t.helmsman);
      const navigator = named(w.navigator, t.navigator);
      if (w.order.kind === 'stay') return said(t.reads.stay(pilot));
      if (w.order.kind === 'attack') return said(t.reads.attack(w.target));
      const to = (w.order.kind === 'travelDirect' ? world?.stars[w.order.to] : world?.globes[w.order.to])?.name ?? '';
      return said(t.reads[w.order.kind](navigator, pilot, to));
    }
    case 'done':
      return said(t.done(orderText(w.order, world), w.found));
    case 'courseDirect':
      return said(t.courseDirect(world?.stars[w.to]?.name ?? ''));
    case 'courseTo':
    case 'orbiting':
    case 'near':
      return said(t[w.kind](world?.globes[w.to]?.name ?? ''));
    case 'outerReaches':
    case 'contactLost':
    case 'lockedOn':
    case 'lockLost':
    case 'stressed':
    case 'buckling':
      return said(t[w.kind]);
    case 'shields':
      return said(t.shields(w.up, t.shieldsWhy[w.why]));
    case 'away':
      return said(t.away[w.sort](TEXT.preview.fight.rounds[w.round] ?? String(w.round), w.count, w.target));
    case 'hit':
      return said(hitText(w));
    case 'attackOver':
      return said(`${t.attack(w.target)} ${t.attackOver[w.why]}`);
    case 'contact':
      return said(t.contact(w.name, w.rangeM.toLocaleString('en-US'), w.clock, w.high));
    case 'warpOn':
      return said(t.warpOn(w.factor, w.to ? bound(w.to) : null));
    case 'warpOff':
      return said(t.warpOff[w.why](w.to ? bound(w.to) : null));
  }
}

/** AuCommDamageInflicted::Text (OpenShoresMain@063e763 src/lib/data/core/aucommpacket.cpp:5199-5258). */
function hitText(w: Extract<PreviewLine['what'], { readonly kind: 'hit' }>): string {
  const t = TEXT.preview.says.hit;
  const parts = (of: 'damage' | 'absorbed'): string => w.did.flatMap((d) => (Math.round(d[of]) > 0 ? [t.of(Math.round(d[of]), t.effects[d.effect] ?? d.effect)] : [])).join(t.and);
  const [damage, absorbed] = [parts('damage'), parts('absorbed')];
  return [t.head(w.crits, w.target), ...(damage ? [t.inflicted(damage)] : []), ...(absorbed ? [t.absorbed(absorbed)] : []), ...(w.destroyed ? [t.destroyed(w.target)] : [])].join(' ');
}

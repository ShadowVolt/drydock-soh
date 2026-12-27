// SPDX-License-Identifier: MIT
// The strip under the view: the most important problem in plain words, how many more there are, Show me, and its
// remedies (INTERIOR_CHECKS' fix): one, or two for a walked space of the user's that no longer fits its room. The problems of what is picked, a room, a thing or a joint, come first. It names rooms and stations, and part
// numbers only while the game's parts show. A lost companion is said here once, with what wasn't recovered, and so are
// that Snap can be turned off. A saved route that broke is listed too. So is what the check knows of rooms, doors and crew,
// and until the check is there it doesn't say that nothing is wrong.
import type * as api from '@drydock-soh/core/api';
import { roomRefOf, type ChecksProblem, type InteriorProblem, type LinkView, type RoomId, type SavedRoute } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { onShownChecks, shownCauses, shownChecks } from '../checks/interior-checks';
import type { DocumentHost } from '../document';
import { el, setText, syncChildren } from '../systems/dom';
import { unbarred } from './hands/rooms-place';
import type { InteriorDeps, InteriorPanel } from './deps';
import { button, Settled } from './fields';
import { Follower } from './follow';
import { gapOffer } from './column/join-rooms';
import { commitRooms } from './room-edits';
import type { InteriorChange } from './state';

/** Half the side of the box Show me frames round a place with nothing drawn there, in feet. */
const NEAR_FT = 6;

/** A problem's sentence as the user reads it: rooms and stations by name, part numbers only with `numbers`. */
export function problemWords(p: InteriorProblem, numbers: boolean): string {
  return numbers ? p.problem.title : p.words;
}
interface Remedy {
  readonly word: string;
  readonly edits: readonly api.Edit[];
}
/** The buttons that mend it, none when nobody but the user can. A gap's are its offers, which the strip asks for. */
export function remedies(p: InteriorProblem): readonly Remedy[] {
  const words: Readonly<Record<string, string>> = TEXT.interior.problems.mend;
  return p.mend.flatMap(({ by, edits }) => (words[by] === undefined ? [] : [{ word: words[by], edits }]));
}

/** A line of the strip: a problem, or a saved route that no longer gets there. */
type Item = { readonly key: string; readonly p: InteriorProblem } | { readonly key: string; readonly route: SavedRoute };

const RANK: Readonly<Record<api.Problem['severity'], number>> = { error: 0, warning: 1, note: 2 };

/** What is picked besides rooms: single parts, and a joint. */
export interface PickedToo {
  readonly parts: readonly number[];
  readonly link: string | null;
}

/** Two of one kind about the same parts and rooms read the same. */
const likeness = (p: InteriorProblem): string => `${p.problem.id}:${p.problem.parts.join(',')}:${p.rooms.join(',')}`;

const HERE: ReadonlySet<api.CauseTopic> = new Set(['rooms', 'doors', 'crew']);

/**
 * `own`, and with them what else the check has of rooms, doors and crew, the worst first and of one weight `own` before the
 * check's: no details, and nothing the user ignores. The interior's own are in the check's list too, so as many of a kind as `own` has are left out of it.
 */
function withChecks(host: DocumentHost, own: readonly InteriorProblem[]): readonly InteriorProblem[] {
  const list: readonly ChecksProblem[] = shownChecks(host).result?.problems ?? [];
  const causes = shownCauses(host)?.causes ?? [];
  const at = causes.filter((c) => HERE.has(c.topic) && c.weight !== 'detail').flatMap((c) => c.problems);
  const have = new Map<string, number>();
  for (const p of own) have.set(likeness(p), (have.get(likeness(p)) ?? 0) + 1);
  const more = at.flatMap((i): InteriorProblem[] => {
    const problem = list[i];
    if (!problem) return [];
    const about = problem.about;
    const p: InteriorProblem = { problem, rooms: about?.rooms ?? [], at: about?.at ?? null, words: problem.said?.title ?? problem.title, link: about?.link ?? null, mend: about?.mend ?? [] };
    const n = have.get(likeness(p)) ?? 0;
    have.set(likeness(p), n - 1);
    return n > 0 ? [] : [p];
  });
  return [...own, ...more].sort((a, b) => RANK[a.problem.severity] - RANK[b.problem.severity]);
}

/** The strip's lines, the first the one it shows: those of the `picked` rooms and of what is picked `too`, then the rest, each errors first and a broken route before the other warnings. */
export function stripItems(problems: readonly InteriorProblem[], routes: readonly SavedRoute[], picked: readonly RoomId[], too: PickedToo = { parts: [], link: null }): readonly Item[] {
  const seen = new Map<string, number>();
  const all = problems.map((p): Item & { p: InteriorProblem } => {
    // Two of one kind about the same parts are told apart by their order.
    const base = likeness(p);
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    return { key: `${base}:${n}`, p };
  });
  const broken = routes.filter((r) => !r.ok).map((route): Item => ({ key: `route:${route.name}`, route }));
  const mine = all.filter((x) => x.p.rooms.some((r) => picked.includes(r)) || x.p.problem.parts.some((id) => too.parts.includes(id)) || (too.link !== null && x.p.link === too.link));
  const rest = all.filter((x) => !mine.includes(x));
  const at = rest.findIndex((x) => RANK[x.p.problem.severity] > 0);
  return [...mine, ...(at < 0 ? [...rest, ...broken] : [...rest.slice(0, at), ...broken, ...rest.slice(at)])];
}

/** What was said once already: the designs whose lost companion was read about. */
const lostRead = new WeakSet<DocumentHost>();

interface Line {
  readonly root: HTMLElement;
  readonly glyph: HTMLElement;
  readonly words: HTMLElement;
  readonly mend: readonly HTMLButtonElement[];
  readonly show: HTMLButtonElement;
}

export class ProblemStrip implements InteriorPanel {
  readonly element = el('div', 'problem-strip');
  private readonly lost = el('div', 'notice');
  private readonly lostText = el('span', 'words');
  private readonly calm = el('p', 'calm');
  private readonly list = el('div', 'lines');
  private readonly more: HTMLButtonElement;
  private readonly lines = new Map<string, Line>();
  private items: readonly Item[] = [];
  private open = false;
  /** The line Show me was pressed on: it stays the first while it is still so, though rooms were picked meanwhile. */
  private held: string | null = null;
  private marked = false;
  private routes: readonly SavedRoute[] = [];
  private links: readonly LinkView[] = [];
  private host: DocumentHost;
  private offChecks: () => void = () => undefined;
  private readonly routesOf: Follower<'savedRoutes'>;
  private readonly linksOf: Follower<'links'>;
  private readonly walkAgain = new Settled(() => this.routesOf.changed());
  private readonly offs: (() => void)[] = [];

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.problems;
    this.host = d.host();
    this.routesOf = new Follower<'savedRoutes'>({
      host: () => d.host(),
      ask: () => (d.host().companion.probes.length ? { kind: 'savedRoutes' } : null),
      got: (r) => {
        this.routes = r;
        this.draw();
      },
    });
    // What mends a gap costs a search for a way round, so it is asked for the gap in the first line alone.
    this.linksOf = new Follower<'links'>({
      host: () => d.host(),
      ask: () => {
        const p = this.firstGap();
        return p ? { kind: 'links', room: p.rooms[0] !== undefined ? roomRefOf(p.rooms[0]) : null } : null;
      },
      got: (l) => {
        this.links = l;
        this.draw();
      },
      failed: () => undefined,
    });
    this.lost.append(this.lostText, button(t.gotIt, () => {
      lostRead.add(d.host());
      this.draw();
    }));
    this.list.id = 'problem-lines';
    this.more = button('', () => {
      this.open = !this.open;
      this.draw();
    }, 'more');
    this.more.setAttribute('aria-controls', this.list.id);
    this.list.setAttribute('aria-live', 'polite');
    this.element.append(this.lost, this.calm, this.list, this.more);
    this.offs.push(
      d.ctx.selection.onChange(() => this.draw()),
      onShownChecks(() => this.draw()),
    );
    this.followChecks();
    this.routesOf.changed();
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (this.d.host() !== this.host) {
      this.host = this.d.host();
      this.routes = [];
      this.links = [];
      this.held = null;
      this.open = false;
      this.unmark();
      this.followChecks();
    }
    if (what.has('design')) this.walkAgain.again();
    if (what.has('view') || what.has('rooms') || what.has('link') || what.has('floor') || what.has('game')) this.draw();
    if (what.has('view')) this.linksOf.changed();
  }

  /** Picks the rooms the problem is about, shows their floor and frames the place. */
  showMe(p: InteriorProblem): void {
    const { state, ctx } = this.d;
    const { view } = ctx;
    if (view.busy()) return;
    if (p.rooms.length) state.pickRooms(p.rooms);
    if (p.link !== null) state.pickLink(p.link);
    // Inside a whole ship there is nothing to see: the ship is cut at the room's floor.
    const floor = p.rooms.map((r) => state.row(r)?.floorFt ?? null).find((z) => z !== null);
    if (floor != null && (state.floor === null || !p.rooms.some((r) => state.atFloor(r)))) state.showFloor(floor);
    // After the rooms and the floor, as picking ends a peek and another floor's spaces aren't drawn: what is out of sight
    // shows for as long as it is looked at, and the switch stays the user's.
    const peeked = view.shown.peek(p.problem.parts);
    if (!p.rooms.length) ctx.selection.set(p.problem.parts.filter((id) => view.scene.object(id) !== null && !peeked.includes(id)));
    ctx.status(peeked.length ? TEXT.interior.problems.peeked : '');
    const points = p.problem.points ?? [];
    view.showMarkers(points);
    this.marked = points.length > 0;
    const at = p.at;
    const box = at
      ? { min: at.map((x) => x - NEAR_FT) as unknown as api.Vec3, max: at.map((x) => x + NEAR_FT) as unknown as api.Vec3 }
      : (view.scene.boxOf(p.problem.parts) ?? view.scene.boxOf(unbarred(this.d.host().design, p.rooms.flatMap((r) => state.row(r)?.contents ?? []))));
    if (box) view.frameOn(box);
  }

  dispose(): void {
    this.walkAgain.stop();
    this.routesOf.stop();
    this.linksOf.stop();
    for (const off of this.offs.splice(0)) off();
    this.offChecks();
    this.unmark();
    this.element.remove();
  }

  private followChecks(): void {
    this.offChecks();
    this.offChecks = this.host.onChecks(() => this.draw());
  }

  private unmark(): void {
    if (this.marked) this.d.ctx.view.showMarkers([]);
    this.marked = false;
  }

  /** The gap in the first line, or null. */
  private firstGap(): InteriorProblem | null {
    const first = this.items[0];
    return first && 'p' in first && first.p.problem.id === 'rooms-gap' ? first.p : null;
  }

  private draw(): void {
    const { state } = this.d;
    const t = TEXT.interior.problems;
    const { view } = state;
    const wasGap = this.firstGap()?.link ?? null;
    const items = stripItems(withChecks(this.d.host(), view?.problems ?? []), this.routes, state.rooms, { parts: this.d.ctx.selection.ids, link: state.link });
    const held = this.held === null ? undefined : items.find((x) => x.key === this.held);
    if (!held) {
      this.held = null;
      this.unmark();
    }
    this.items = held ? [held, ...items.filter((x) => x !== held)] : items;

    // Only a file that was there and couldn't be read is a lost one: a ship made elsewhere never had any.
    const lost = this.d.ctx.session.companionLost && !lostRead.has(this.host) ? (view?.lost ?? []) : [];
    setText(this.lostText, lost.length ? t.lost(lost.join('; ')) : '');
    this.lost.hidden = lost.length === 0;

    const checks = shownChecks(this.d.host());
    setText(this.calm, checks.updating ? t.checking : checks.failed !== null ? t.notChecked : checks.result ? t.none : t.checking);
    this.calm.hidden = this.items.length > 0 || !view?.rooms.length;
    const shown = this.items.slice(0, this.open ? undefined : 1);
    for (const key of [...this.lines.keys()]) if (!shown.some((x) => x.key === key)) this.lines.delete(key);
    syncChildren(this.list, shown.map((x, i) => this.line(x, i === 0).root));
    this.list.hidden = shown.length === 0;
    const more = this.items.length - 1;
    this.more.hidden = more < 1;
    setText(this.more, this.open ? t.fewer : t.more(more));
    this.more.setAttribute('aria-expanded', String(this.open));
    this.element.hidden = [this.lost, this.calm, this.list].every((e) => e.hidden);
    if ((this.firstGap()?.link ?? null) !== wasGap) {
      this.links = [];
      this.linksOf.changed();
    }
  }

  private line(x: Item, first: boolean): Line {
    const t = TEXT.interior.problems;
    let line = this.lines.get(x.key);
    if (!line) {
      const { key } = x;
      // The design moves on under a line, so a press looks its problem up again.
      const now = (): Item | undefined => this.items.find((i) => i.key === key);
      line = {
        root: el('div', 'line'),
        glyph: el('span', 'glyph'),
        words: el('span', 'words'),
        mend: [0, 1].map((n) => button('', () => {
          const i = now();
          if (i && 'p' in i) this.mend(i.p, i === this.items[0], n);
        }, 'mend')),
        show: button(t.showMe, () => {
          const i = now();
          if (!i) return;
          this.held = key;
          if ('p' in i) this.showMe(i.p);
          else this.d.state.openTool('route', { route: i.route.name });
          this.draw();
        }),
      };
      line.root.append(line.glyph, line.words, ...line.mend, line.show);
      this.lines.set(key, line);
    }
    const p = 'p' in x ? x.p : null;
    const severity = p?.problem.severity ?? 'warning';
    line.glyph.className = `glyph ${severity === 'error' ? 'problem' : severity}`;
    setText(line.words, p ? problemWords(p, this.d.state.gameParts) : t.route((x as { route: SavedRoute }).route.name));
    line.root.title = p ? [p.problem.detail, p.problem.fix].filter(Boolean).join('\n') : ((x as { route: SavedRoute }).route.why ?? '');
    const mend = p ? this.remediesOf(p, first) : [];
    line.mend.forEach((b, i) => {
      b.hidden = mend[i] === undefined;
      setText(b, mend[i]?.word ?? '');
    });
    return line;
  }

  private remediesOf(p: InteriorProblem, first: boolean): readonly Remedy[] {
    const own = remedies(p);
    if (own.length || !first || p.link === null || p.problem.id !== 'rooms-gap') return own;
    const link = this.links.find((l) => l.key === p.link);
    for (const [offer, word] of [['join', TEXT.interior.links.join], ['way', TEXT.interior.links.way]] as const) {
      if (!link?.offers.includes(offer)) continue;
      const o = gapOffer(link, offer);
      if ('edits' in o) return [{ word, edits: o.edits }];
    }
    return [];
  }
  private mend(p: InteriorProblem, first: boolean, n: number): void {
    const r = this.remediesOf(p, first)[n];
    if (r) void commitRooms(this.d, r.word, p.rooms, r.edits);
  }
}

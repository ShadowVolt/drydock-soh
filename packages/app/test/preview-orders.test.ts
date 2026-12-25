// SPDX-License-Identifier: MIT
// The windows of orders, by their keys: what the models hold and what is sent. No page: a window that isn't shown draws nothing.
import type { PreviewChange, PreviewLine, PreviewOrders, PreviewPerson, PreviewUnitOrder, PreviewWorld } from '@drydock-soh/core-rs';
import { describe, expect, it, vi } from 'vitest';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { Chat } from '../src/renderer/preview/chat';
import { knowsAll, lineOf } from '../src/renderer/preview/crew-lines';
import { FightPanel } from '../src/renderer/preview/fight-panel';
import { Hud } from '../src/renderer/preview/hud';
import { MissionWindow, timeText } from '../src/renderer/preview/mission-window';
import { UnitWindow } from '../src/renderer/preview/unit-window';
import { actionFor, clashes, keymapOf, settingsKeymap, withKeys, type Binding } from '../src/shared/keys';
import type { PreviewAsk, PreviewFightList, PreviewTargetPart } from '../src/shared/preview-protocol';
import { TEXT } from '../src/shared/text';

const middle = [0, 0, 0];
const world: PreviewWorld = {
  stars: [{ name: 'Home', middle, radius: 1, color: middle }, { name: 'Far', middle, radius: 1, color: middle }],
  globes: [{ name: 'Home I', star: 0, round: null, middle, own: middle, radius: 1, air: 1, sea: true, pictures: [], airColor: [], water: 0, look: null }],
  start: middle,
  planet: false,
  made: { setting: 'space', lowest: 0 },
};
const orders: PreviewOrders = { now: 0, active: true, orders: [{ id: 7, order: { kind: 'stay' } }], con: null, lacks: ['noCon'], system: 0, stars: [1e6, 3e8], globes: [1e8], rooms: ['Bridge'], enemies: false };
const person = (who: number, role: PreviewPerson['role'], number: number): PreviewPerson => ({ who, role, number, name: `${role === 'officer' ? 'LTJG A' : 'PO B'}${number}`, called: `${role === 'officer' ? 'Lieutenant JG A' : 'Petty Officer B'}${number}`, berth: 1, doing: { kind: 'stays' }, room: null, troubles: [] });
const crew = [person(0, 'officer', 1), person(1, 'crew', 1), person(2, 'crew', 2)];

const mission = (): { w: MissionWindow; sent: PreviewChange[] } => {
  const sent: PreviewChange[] = [];
  const w = new MissionWindow({ parent: null as unknown as HTMLElement, keymap: () => [], send: (c) => sent.push(c), person: () => null });
  w.reset();
  w.follow(world, null);
  return { w, sent };
};
const units = (): { w: UnitWindow; sent: [readonly number[], PreviewUnitOrder][] } => {
  const sent: [readonly number[], PreviewUnitOrder][] = [];
  const w = new UnitWindow({ parent: null as unknown as HTMLElement, keymap: () => [], name: () => '', send: (who, o) => sent.push([who, o]) });
  w.reset();
  w.take(crew);
  w.takeRooms(['Bridge']);
  return { w, sent };
};

describe('the windows of orders', () => {
  it('F9 and F2 open the Spacecraft window, Shift+F3 the unit orders, and no default clashes', () => {
    for (const set of ['classic', 'modern'] as const) {
      const map = keymapOf(set);
      const press = (code: string, shift = false) => actionFor({ code, ctrl: false, shift, alt: false }, ['preview'], map);
      expect([press('F9'), press('F2'), press('F3', true), press('ArrowLeft'), press('ArrowRight')]).toEqual(['preview.mission', 'preview.mission', 'preview.units', 'preview.windowLeft', 'preview.windowRight']);
      expect(clashes(map)).toEqual([]);
    }
  });

  it('opened, Enter alone gives Travel Direct home, before any answer of the mission has come', () => {
    const { w, sent } = mission();
    w.enter();
    expect(sent).toEqual([{ kind: 'new', order: { kind: 'travelDirect', to: 0 } }]);
  });

  it('Delete walks the mission, the other buttons the orders to give', () => {
    const { w, sent } = mission();
    w.take(orders);
    w.right();
    w.down();
    w.enter(); // Add the second system
    w.right();
    w.enter(); // Delete the one listed
    w.right();
    w.enter(); // Clear
    expect(sent).toEqual([{ kind: 'add', order: { kind: 'travelDirect', to: 1 } }, { kind: 'delete', id: 7 }, { kind: 'clear' }]);
    expect(w.model().warnings).toHaveLength(1);
  });

  it('the order to attack is offered, last, only where there can be an enemy', () => {
    const { w } = mission();
    w.take(orders);
    const off = w.model().lists[1]!.rows.map((r) => r.text);
    w.take({ ...orders, enemies: true });
    expect(w.model().lists[1]!.rows.map((r) => r.text)).toEqual([...off, TEXT.preview.orders.mission.order.attack]);
  });

  it('a globe far off says to travel there first', () => {
    const { w } = mission();
    w.take(orders);
    const rows = w.model().lists[1]!.rows;
    expect(rows[2]!.note).toContain(TEXT.preview.orders.mission.far);
    expect(rows[0]!.note).not.toContain(TEXT.preview.orders.mission.far);
  });

  it('Right, Enter sends everyone to stations; one picked person alone gets it', () => {
    const all = units();
    all.w.right();
    all.w.enter();
    expect(all.sent).toEqual([[[0, 1, 2], { kind: 'stations' }]]);
    const one = units();
    for (let i = 0; i < 7; i++) one.w.down(); // past the six groups, the second person
    one.w.enter();
    one.w.right();
    one.w.enter();
    expect(one.sent).toEqual([[[1], { kind: 'stations' }]]);
  });

  it('the con goes to the officers until the user goes to another row, and all else to everyone', () => {
    const { w, sent } = units();
    for (let i = 0; i < 4; i++) w.right();
    w.enter();
    for (let i = 0; i < 3; i++) w.left();
    w.enter();
    w.clickButton(4);
    expect(sent).toEqual([[[0], { kind: 'takeCon' }], [[0, 1, 2], { kind: 'stations' }], [[0], { kind: 'takeCon' }]]);
    // Everyone is there to be chosen, as in the game.
    w.clickRow(0, 0);
    w.clickButton(4);
    expect(sent.at(-1)).toEqual([[0, 1, 2], { kind: 'takeCon' }]);
  });

  it('Go To Room asks which room, and Esc steps back before it closes', () => {
    const { w, sent } = units();
    w.right();
    w.right();
    w.enter();
    expect(w.back()).toBe(true);
    expect(w.back()).toBe(false);
    w.enter();
    w.enter();
    expect(sent).toEqual([[[0, 1, 2], { kind: 'goToRoom', room: 'Bridge' }]]);
  });

  it('a row answers to the press, though the window is drawn anew before the button is up', () => {
    const dom = installFakeDom();
    try {
      const sent: PreviewUnitOrder[] = [];
      const w = new UnitWindow({ parent: dom.body as unknown as HTMLElement, keymap: () => [], name: () => '', send: (_who, o) => sent.push(o) });
      w.show();
      w.take(crew);
      const root = dom.body.children[0]!;
      const press = (sel: string): void => root.fire('pointerdown', { button: 0, target: root.querySelector(sel) as FakeEl });
      press('[data-row="7"]'); // the second person, past the six groups
      w.take(crew.map((p) => ({ ...p, room: 'Bridge' })));
      press('[data-button="1"]');
      expect(sent).toEqual([{ kind: 'stations' }]);
      expect(w.who()).toEqual([1]);
    } finally {
      dom.restore();
    }
  });

  // These are the game's own words, held to its source: in another language they aren't.
  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('the crew speak in the game’s words, and by the names it gives them', () => {
    const said = (who: number | null, what: PreviewLine['what']): string => {
      const { who: name, text } = lineOf({ at: 0, who, what }, crew, world, 'Marram');
      return `${name}: ${text}`;
    };
    expect(said(1, { kind: 'answers', order: 'takeCon', room: null, many: false })).toBe(`PO B1: ${TEXT.preview.says.answers.crew.takeCon(false)}`);
    expect(said(0, { kind: 'done', order: { kind: 'travelDirect', to: 1 }, found: true })).toBe('LTJG A1: Travel direct to Far. Arrived, sir.');
    // A superior calls them by their rank in full; an empty seat by its work.
    expect(said(0, { kind: 'reads', order: { kind: 'orbit', to: 0 }, pilot: 2, navigator: null, target: null })).toBe('LTJG A1: Navigator plot a course to Home I. Give me a standard orbit there Petty Officer B2.');
    expect(said(0, { kind: 'attackOver', why: 'yellow', target: 'Draco' })).toBe('LTJG A1: Attack Draco. Yellow alert! Breaking off the attack, sir.');
    expect(said(1, { kind: 'warpOff', why: 'tooFast', to: { kind: 'star', which: 1 } })).toBe('PO B1: Warp drive disengaged in Far. This could get bumpy.');
    expect(said(1, { kind: 'contact', name: 'Draco Q87', rangeM: 4200, clock: 3, high: 1 })).toBe("PO B1: Sensor contact! Tracking enemy unit Draco Q87. Range is 4,200m 3 o'clock high.");
    expect(said(2, { kind: 'shields', up: false, why: 'lowOnFuel' })).toBe('PO B2: Ship is low on fuel. Switching shields off, sir.');
    expect(said(null, { kind: 'away', target: 'Draco', round: 56, count: 5, sort: 'missile' })).toBe('Marram: 5 Large Missile Bl Thumper away, locked on Draco.');
    const did = [{ effect: 'heat', damage: 120, absorbed: 40 }, { effect: 'bludgeon', damage: 0, absorbed: 9 }];
    expect(said(null, { kind: 'hit', target: 'Draco', crits: 1, did, destroyed: true })).toBe('Marram: Critical Hit Draco! Inflicted 120 hits of Burning damage. 40 hits of Burning damage and 9 hits of Bludgeon damage absorbed. Draco destroyed!');
    expect(knowsAll({ at: 0, who: 0, what: { kind: 'reads', order: { kind: 'stay' }, pilot: 9, navigator: null, target: null } }, crew)).toBe(false);
    expect(knowsAll({ at: 0, who: null, what: { kind: 'stressed' } }, [])).toBe(true);
    expect(timeText(125)).toBe('2 min 5 s');
  });
});

describe('the chat of the crew', () => {
  const open = (then: (chat: Chat, root: FakeEl, texts: () => string[]) => void): void => {
    const dom = installFakeDom();
    try {
      const chat = new Chat({ parent: dom.body as unknown as HTMLElement });
      chat.begin(true);
      const root = dom.body.children[0]!;
      then(chat, root, () => root.querySelector('.lines')!.children.map((p) => p.text()));
      chat.end();
      expect(dom.body.children).toEqual([]);
    } finally {
      dom.restore();
    }
  };

  it('has each line for ten of the ship’s seconds, the last ten at once, and all of them with the cursor free', () =>
    open((chat, root, texts) => {
      expect(root.hidden).toBe(true);
      chat.tick(1_000);
      chat.say('PO B1', 'one');
      expect([root.hidden, texts()]).toEqual([false, [TEXT.preview.chat.line('PO B1', 'one', 1)]]);
      chat.tick(8_000);
      for (let i = 0; i < 12; i++) chat.say('PO B1', `line ${i}`);
      expect(texts()).toEqual(Array.from({ length: 10 }, (_, i) => TEXT.preview.chat.line('PO B1', `line ${i + 2}`, 1)));
      chat.tick(18_000);
      expect(root.hidden).toBe(true);
      chat.cursorFree(true);
      expect([root.hidden, texts().length]).toEqual([false, 13]);
      expect(texts()[0]).toMatch(/\d/);
      expect(texts()[0]!.endsWith(` ${TEXT.preview.chat.line('PO B1', 'one', 1)}`)).toBe(true);
    }));

  it('counts what the same one says again at once, and goes with its key and with the screen', () =>
    open((chat, root, texts) => {
      for (let k = 0; k < 3; k++) {
        chat.tick(k * 9_000);
        chat.say('Marram', 'Hull buckling due to atmospheric pressure.');
      }
      expect(texts()).toEqual([TEXT.preview.chat.line('Marram', 'Hull buckling due to atmospheric pressure.', 3)]);
      expect([chat.toggle(), root.hidden, chat.toggle(), root.hidden]).toEqual([false, true, true, false]);
      chat.screen(false);
      expect(root.hidden).toBe(true);
    }));
});

describe('the fight panel', () => {
  const t = TEXT.preview.fight;
  const hurt = { name: null, kind: null, at: null, structure: 100, structureHurt: 0, sideFull: 0, sides: [], systems: [], onFire: false, acid: false, ended: null } as const;
  const list: PreviewFightList = { now: 0, shots: [], tally: { shots: 900, met: 700, missed: 150, under: 0, took: [0, 0, 0, 0, 0, 0] }, enemyTally: { shots: 0, met: 0, missed: 0, under: 0, took: [0, 0, 0, 0, 0, 0] }, enemy: null, refused: [], held: [], bears: [], ships: [{ ...hurt, structureHurt: 100, ended: 'structure' }, { ...hurt, name: 'Other', kind: 'Starship', at: [0, 3281, 0] }] };
  const guns = { quality: 87, holdFire: false, skillMs: 2000, guns: [] };
  const panel = (files: string[]): { w: FightPanel; sent: PreviewAsk[]; texts: () => string[]; pick: () => Promise<void> } => {
    const sent: PreviewAsk[] = [];
    const w = new FightPanel({ parent: null as unknown as HTMLElement, keymap: () => [], send: (a) => sent.push(a), pick: () => Promise.resolve({ name: files.shift()!, bytes: new Uint8Array() }), name: () => '' });
    w.reset();
    const pick = async (): Promise<void> => {
      w.up();
      w.up();
      w.up();
      w.down();
      w.enter();
      await Promise.resolve();
      await Promise.resolve();
    };
    return { w, sent, pick, texts: () => w.model().lists[0]!.rows.map((r) => r.text) };
  };

  it('a file that is refused leaves the last good one to load again', async () => {
    const { w, texts, pick } = panel(['Good', 'Bad']);
    await pick();
    expect(w.busy).toBe(true);
    w.targeted(null);
    expect([w.busy, texts().includes(t.target.again('Good'))]).toEqual([false, true]);
    await pick();
    w.targeted('Bad is a building. Pick a ship.');
    expect([texts().includes(t.target.again('Good')), texts().includes(t.target.again('Bad')), w.model().warnings]).toEqual([true, false, ['Bad is a building. Pick a ship.']]);
  });

  it('an enemy of the start has the user\'s ship made ready too, and one called in later has not', async () => {
    const { w, sent, pick } = panel(['Later']);
    w.begin({ name: 'Start', bytes: new Uint8Array(), behaves: 'attacks', quality: null, rangeM: 1_000 });
    w.targeted(null);
    await pick();
    expect(sent.filter((a) => a.type === 'target').map((a) => 'ready' in a)).toEqual([true, false]);
  });

  it('with enemies on, a target is loaded with what it is to do, fighting on first', async () => {
    const { w, sent, pick } = panel(['Good']);
    w.takeOrders({ ...orders, enemies: true });
    await pick();
    expect(sent.at(-1)).toMatchObject({ type: 'target', behaves: 'fightsOn' });
  });

  it('another start that took the enemy away is said once in the view, and in the panel until there is another target', () => {
    const { w } = panel([]);
    const frame = (left: number | null): never => ({ now: 0, flying: { ship: new Float64Array(16), speed: [0, 0, 0] }, fight: { enemy: null, changes: null, lost: null, cleared: null, left } }) as never;
    expect([w.follow(frame(70)), w.follow(frame(70)), w.model().warnings]).toEqual([[TEXT.preview.enemy.leftSaid], [], [TEXT.preview.enemy.left]]);
    w.follow(frame(null));
    expect(w.model().warnings).toEqual([]);
  });

  it("the target's systems and hits are named by its own parts, not by those of the user's ship with the same numbers", () => {
    const { w, texts } = panel([]);
    w.targeted(null, true, [{ id: 4, typeName: 'Hull', group: '', name: 'Keel' }]);
    const lost = [{ system: 4, part: 4, most: 10, hurt: 3 }];
    w.takeFight({ ...list, shots: [{ id: 1, at: 0, ended: 0, gun: 2, by: null, ship: 'own', quirk: null, round: 55, count: 1, quality: 1, came: { kind: 'met', ship: 'target', side: null, part: 4 }, hits: [] }], ships: [list.ships[0]!, { ...list.ships[1]!, systems: lost }] });
    w.clickButton(2);
    const named = 'Keel';
    expect(texts()).toContain(t.results.lost(named, '3', '10'));
    expect(w.model().lists[0]!.rows.some((r) => r.note?.includes(t.results.came.met(true, named)))).toBe(true);
  });

  it('a shot keeps the names of the target it was listed with, once another has taken its place', () => {
    const { w, texts } = panel([]);
    const part = (name: string): PreviewTargetPart => ({ id: 4, typeName: 'Hull', group: '', name });
    const shot = { id: 1, at: 0, ended: 0, gun: 4, by: 1, ship: 'target', quirk: null, round: 55, count: 1, quality: 1, came: { kind: 'nothing' }, hits: [] } as const;
    w.targeted(null, true, [part('Old bay')]);
    w.takeFight({ ...list, shots: [shot] });
    w.targeted(null, true, [part('New bay')]);
    w.takeFight({ ...list, shots: [shot] });
    w.clickButton(2);
    expect(texts().filter((x) => x.includes('bay'))).toEqual([TEXT.preview.enemy.shot(0, 'Old bay', 1, TEXT.preview.fight.rounds[55]!)]);
  });

  it('once the fight has stopped, a gun says that, not that the crew are holding fire', () => {
    const { w } = panel([]);
    w.follow({ now: 0, flying: { ship: new Float64Array(16), speed: [0, 0, 0] }, fight: { enemy: null, changes: null, lost: 5, cleared: null, left: null } } as never);
    w.takeGuns({ ...guns, guns: [{ gun: 2, turret: false, round: 55, takes: [55], left: null }] } as never);
    w.takeFight({ ...list, bears: [{ gun: 2, user: false, why: { kind: 'holdFire' } }] } as never);
    w.clickButton(1);
    const notes = w.model().lists[0]!.rows.map((r) => r.note ?? '').join(' ');
    expect([notes.includes(t.why.stopped), notes.includes(t.why.holdFire)]).toEqual([true, false]);
  });

  it('a cloaked enemy that is detected is said to be cloaked, with its shields down', () => {
    const { w, texts } = panel([]);
    const enemy = (hidden: boolean, cloaked: boolean) => ({ posture: 'offensive', alert: 'green', officer: true, unmanned: [], attacks: false, hidden, cloaked }) as const;
    const said: string[] = [TEXT.preview.enemy.cloaked, TEXT.preview.enemy.detected];
    const shown = (hidden: boolean, cloaked: boolean): string[] => (w.takeFight({ ...list, enemy: enemy(hidden, cloaked) }), texts().filter((x) => said.includes(x)));
    expect([shown(true, true), shown(false, true), shown(false, false)]).toEqual([[said[0]], [said[1]], []]);
  });

  it('no more is lost than there was, though a hit goes whole into one system', () => {
    const { w, texts } = panel([]);
    w.takeFight({ ...list, ships: [list.ships[0]!, { ...list.ships[1]!, structure: 808, structureHurt: 937, systems: [{ system: 4, part: 4, most: 10, hurt: 30 }], ended: 'structure' }] });
    expect(texts()).toContain(t.target.structure('0', '808'));
    w.clickButton(2);
    expect(texts()).toEqual(expect.arrayContaining([t.results.lost(t.results.structure, '808', '808'), t.results.lost(TEXT.parts.unknown(4), '10', '10')]));
  });

  it('says that shields of 2 units stop nothing, and which side is too low', () => {
    const { w, texts } = panel([]);
    const side = (name: 'front' | 'back', charge: number) => ({ side: name, charge, down: 0, stops: charge > 2 });
    const shields = (sideFull: number, front: number): void => w.takeFight({ ...list, ships: [list.ships[0]!, { ...list.ships[1]!, sideFull, sides: [side('front', front), side('back', sideFull)] }] });
    w.clickButton(2);
    shields(2, 2);
    expect([texts().includes(t.results.weak('2')), texts().includes(t.results.side(t.results.sides.front, '2', '2'))]).toEqual([true, false]);
    shields(50, 1);
    const notes = w.model().lists[0]!.rows.filter((r) => r.note?.includes(t.results.tooLow));
    expect([texts().includes(t.results.weak('50')), notes.map((r) => r.text)]).toEqual([false, [t.results.side(t.results.sides.front, '1', '50')]]);
  });

  it('a held arrow on the range moves the target and asks nothing else', () => {
    const { w, sent } = panel([]);
    w.takeFight(list);
    w.down();
    w.down();
    for (let i = 0; i < 5; i++) w.right();
    expect(sent.map((a) => a.type)).toEqual(Array(5).fill('changeTarget'));
  });

  it('counts by the core and not by the list, says that your own ship would be gone, and is busy while an estimate is out', () => {
    const { w, sent, texts } = panel([]);
    w.follow({ now: 0, flying: { ship: new Float64Array(16), speed: [0, 0, 0] }, fight: null } as never);
    w.takeGuns(guns);
    w.takeFight(list);
    w.clickButton(2);
    expect(texts()).toEqual(expect.arrayContaining([t.results.soFar(900, 700, 150, 50, 0), t.results.ownEnded]));
    expect([sent.at(-1)!.type, w.busy]).toEqual(['estimate', true]);
    w.takeEstimate({ type: 'estimate', estimate: null, checked: null, rangeM: 1000 });
    expect(w.busy).toBe(false);
    // The chance to hit goes by the speed as well.
    const asked = sent.length;
    w.tick(0);
    expect(sent.slice(asked).map((a) => a.type)).toEqual(['guns', 'fight', 'crew']);
    w.follow({ now: 0, flying: { ship: new Float64Array(16), speed: [600, 0, 0] }, fight: null } as never);
    w.tick(2_000);
    expect(sent.at(-1)!.type).toBe('estimate');
  });
});

describe('the lines over the view', () => {
  const lines = (frames: readonly { setting: string; held: boolean; seat: string | null; moored?: boolean; onHold?: boolean; lift?: number; trail?: boolean; up?: number }[], o: { box?: 'top' | 'foot'; cold?: boolean; keymap?: readonly Binding[]; free?: 'toggled' | 'held' } = {}): string[] => {
    const dom = installFakeDom();
    vi.stubGlobal('HTMLElement', FakeEl);
    try {
      const parent = document.createElement('div');
      const hud = new Hud({ parent, keymap: () => o.keymap ?? keymapOf('classic'), name: () => '' });
      const frame = ({ setting, held, seat, moored = false, onHold = false, trail = false, up = 0 }: (typeof frames)[number], i: number): never =>
        ({
          now: i * 100, setting, power: !o.cold, light: null, parent: 'world', gearDown: null, person: null, prompts: [], said: [],
          body: Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1),
          stations: { seat: seat === null ? null : { kind: seat, panel: null, chair: [], camera: null }, stopped: null },
          flying: { speed: [0, 0, up], warns: null, hits: 0, held, moored, onHold, trail, tunnel: 0 },
        }) as never;
      hud.begin({ began: 'outside', beganPart: null, notYet: ['fallDamage'], noHull: false, frame: frame(frames[0]!, 0) } as never, { setting: 'space', powerOn: !o.cold, view: 'first', body: null, keys: 'classic' } as never);
      if (o.free) hud.cursorFree(o.free);
      return frames.map((f, i) => {
        hud.lift = f.lift ?? 0;
        hud.follow(frame(f, i));
        return (parent.querySelector(`.${o.box ?? 'top'}`) as unknown as FakeEl).text();
      });
    } finally {
      vi.unstubAllGlobals();
      dom.restore();
    }
  };

  it('what is said of a start afloat goes once the ship is put on the ground, and stays gone', () => {
    const says = lines(['space', 'space', 'ground', 'space'].map((setting) => ({ setting, held: false, seat: null })));
    expect(says.map((s) => s.includes(withKeys(TEXT.preview.began.outside, keymapOf('classic'))))).toEqual([true, true, false, false]);
  });

  it('a lift key held at the helm with the drive off says so, and names the key; not while the drive answers', () => {
    const at = { setting: 'ground', held: false, seat: 'helm' };
    const says = lines([at, { ...at, lift: 1 }, { ...at, lift: 1, trail: true }, { ...at, lift: 1, up: 20 }, { ...at, lift: 1, moored: true }, { ...at, seat: null, lift: 1 }]);
    expect(says.map((s) => s.includes(withKeys(TEXT.preview.driveOff, keymapOf('classic'))))).toEqual([false, true, false, false, false, false]);
    // The key it names is the one of these keys.
    expect(withKeys(TEXT.preview.driveOff, keymapOf('classic'))).not.toBe(withKeys(TEXT.preview.driveOff, keymapOf('modern')));
  });

  it('at the helm it says why the ship does not answer: moored, or its drive on Hold', () => {
    const t = TEXT.preview;
    const says = lines([{ setting: 'space', held: false, seat: null, moored: true, onHold: true }, { setting: 'space', held: false, seat: 'helm', moored: true }, { setting: 'space', held: false, seat: 'helm', onHold: true }]);
    expect(says.map((s) => [s.includes(t.moored), s.includes(t.onHold)])).toEqual([[false, false], [true, false], [false, true]]);
  });

  it('with the cursor let go, the row at the bottom says how to look around again, at a station too', () => {
    const foot = (free?: 'toggled' | 'held'): string => lines([{ setting: 'space', held: false, seat: 'helm' }], { box: 'foot', free })[0]!;
    expect([foot(), foot('toggled'), foot('held')].map((s) => [TEXT.preview.foot.freeCursor, TEXT.preview.foot.takeCursor].map((t) => s.includes(withKeys(t, keymapOf('classic')))))).toEqual([[true, false], [false, true], [false, false]]);
  });

  it('a cold ship says the one key that is not the game\'s, and the row at the bottom has no other of the game\'s than those the user moved', () => {
    const cold = [{ setting: 'space', held: true, seat: null }];
    expect(lines(cold, { cold: true })[0]).toBe([withKeys(TEXT.preview.cold, keymapOf('classic')), withKeys(TEXT.preview.began.outside, keymapOf('classic'))].join(''));
    const [foot] = lines(cold, { box: 'foot' });
    const t = TEXT.preview.foot;
    for (const theirs of [t.tune, t.fight, t.again]) expect(foot).toContain(withKeys(theirs, keymapOf('classic')));
    for (const games of [t.light, t.brighter, t.darker, t.above, t.mission]) expect(foot).not.toContain(withKeys(games, keymapOf('classic')));
    const moved = settingsKeymap({ keymap: [{ action: 'preview.light', context: 'preview', chords: [{ code: 'KeyT' }] }], previewKeys: 'classic' });
    expect(lines(cold, { box: 'foot', keymap: moved })[0]).toContain(withKeys(t.light, moved));
  });

  it('at the helm of a ship whose drive has not worked yet it says that the ship is held, and nowhere else', () => {
    const says = lines([{ setting: 'space', held: true, seat: null }, { setting: 'space', held: true, seat: 'helm' }, { setting: 'ground', held: true, seat: 'helm' }, { setting: 'space', held: false, seat: 'helm' }]);
    expect(says.map((s) => s.includes(TEXT.preview.held))).toEqual([false, true, false, false]);
  });
});

// SPDX-License-Identifier: MIT
// What Play makes of what comes while the ship runs: steps of the design, a tune that is refused, a failed save, a graphics card that starts over, another target.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { ChangeRecord, How } from '@drydock-soh/core-rs';
import { EnemyView } from '../src/renderer/preview/enemy-view';
import { PreviewMode } from '../src/renderer/preview/preview-mode';
import { TunePanel } from '../src/renderer/play/tune-panel';
import type { OtherShip } from '../src/renderer/preview/other-ship';
import { PreviewRunner, type PreviewCalls } from '../src/worker/preview-runner';
import { keymapOf } from '../src/shared/keys';
import type { PreviewPose, PreviewSays } from '../src/shared/preview-protocol';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const hull = (x: number): api.Edit => api.addPartOfType('Hull', { faces: api.box([-2, -2, -2], [x, 18, 14]) });
const small = api.applyEdits(api.newDesign('spacecraft', 'Ship'), [hull(44)]).design;
const long = api.applyEdits(api.newDesign('spacecraft', 'Ship'), [hull(60)]).design;

describe('Play, as the design and the page go on beside it', () => {
  let dom: ReturnType<typeof installFakeDom>;
  let canvas: FakeEl;
  let change: (e: unknown, by: 'user' | 'claude', said: undefined, record: ChangeRecord | null) => void;
  let quality: number;
  const said = { status: [] as string[], hud: [] as string[], tune: [] as string[], changed: [] as unknown[], undone: [] as string[], list: [] as boolean[], posted: [] as { type: string; quality?: number }[] };
  const host = {
    design: small, inPlace: false,
    get companion() {
      return { quality } as never;
    },
    onChange: (fn: typeof change) => ((change = fn), () => undefined),
    previewLoad: () => new Promise(() => undefined),
    undo: () => (said.undone.push('undo'), step('undo'), Promise.resolve(null)),
    redo: () => (said.undone.push('redo'), step('redo'), Promise.resolve(null)),
  };
  const step = (how: How, o: { by?: 'user' | 'claude'; companion?: string[] } = {}): void => change({}, o.by ?? 'user', undefined, { how, companion: o.companion ?? [] } as never);
  type Inside = { state: string; now: unknown; hear(m: PreviewSays): void; back(which: 'undo' | 'redo'): void; backs: Promise<void>; changedBy: 'user' | null; stepped(by: 'user', record?: null): void };
  let play: PreviewMode;
  let inside: Inside;

  beforeEach(() => {
    for (const list of Object.values(said)) list.length = 0;
    quality = 100;
    host.design = small;
    vi.spyOn(api, 'qualityOf').mockImplementation(() => quality);
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] }); // the clicks swallowed on leaving wait past the case's page
    dom = installFakeDom();
    vi.stubGlobal('HTMLElement', FakeEl);
    vi.stubGlobal('cancelAnimationFrame', () => undefined);
    Object.assign(window, { addEventListener: () => undefined, removeEventListener: () => undefined });
    const view = document.createElement('div') as unknown as FakeEl;
    canvas = document.createElement('canvas') as unknown as FakeEl;
    view.append(canvas as never);
    play = new PreviewMode({
      element: view, scene: { frameBox: () => null }, host: () => host, holdSteps: () => undefined, surface: () => null,
      viewport: { cssSize: [100, 100], basis: () => ({ toward: [0, -1, 0] }), walkersEye: () => [0, 0, 0], ray: () => null, setEye: () => undefined },
      keymap: () => keymapOf('classic'), body: () => null, keys: () => 'classic', views: () => undefined, hudStrength: () => 5, hasKeys: () => undefined,
      status: (t: string) => void said.status.push(t), start: { now: { setting: 'space', stands: 'view' }, enemy: null }, guide: () => null, keyList: (on: boolean) => void said.list.push(on), ended: () => undefined,
    } as never);
    inside = play as unknown as Inside;
    play.enter();
  });
  afterEach(() => {
    play.leave('back');
    vi.restoreAllMocks();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    dom.restore();
  });
  /** The ship is there. */
  const run = (): void => {
    const end = (): void => undefined;
    const window = { end, cursorFree: end };
    inside.now = {
      host, design: small, port: { post: (m: { type: string }) => void said.posted.push(m), end },
      wishes: { clear: end }, seated: { clear: end }, between: { clear: end },
      hud: { paused: end, cursorFree: end, designChanged: (by: unknown) => void said.changed.push(by), heard: (t: string) => void said.hud.push(t), end },
      tune: { cursorFree: end, say: (t: string) => void said.tune.push(t), stepped: end, beforeUndo: () => Promise.resolve(), end },
      fight: { cursorFree: end, shipTuned: end, follow: () => [], end }, ship: { follow: end, end }, stations: { seat: null, follow: end, end }, light: { follow: end, end }, people: { follow: end, end },
      mission: { ...window, follow: end }, bar: { update: end, show: end, end }, side: { show: end, cursorFree: end, end }, crew: { cursorFree: end, end }, chat: { begin: end, tick: end, say: end, screen: end, cursorFree: end, end }, units: { ...window, cursorFree: end }, world: null, ground: null, fightView: null,
    };
    inside.state = 'running';
  };
  const back = async (which: 'undo' | 'redo'): Promise<void> => {
    inside.back(which);
    await inside.backs;
  };

  it("Tune's Undo stops at the step where Play began, and its Redo brings nothing older back", async () => {
    run();
    await back('undo');
    await back('redo');
    expect([said.undone, said.tune]).toEqual([[], [TEXT.play.tune.noUndo, TEXT.play.tune.noRedo]]);
    step('step');
    // Two presses at once: the second waits for the first.
    inside.back('undo');
    await back('undo');
    expect(said.undone).toEqual(['undo']);
    await back('redo');
    await back('redo');
    expect(said.undone).toEqual(['undo', 'redo']);
    // A drag put back gives the redo back that it had cleared.
    await back('undo');
    step('step');
    step('takenBack');
    await back('redo');
    expect(said.undone).toEqual(['undo', 'redo', 'undo', 'redo']);
  });

  it('pictures painted while the ship is on its way are told, and a slider after them leaves the line there', () => {
    step('step', { companion: ['surface'] });
    expect(inside.changedBy).toBe('user');
    run();
    inside.stepped('user', null);
    expect(said.changed.at(-1)).toBe('user');
    step('step', { by: 'claude' });
    expect(said.changed.at(-1)).toBe('user');
  });

  it('a step that came while a refused tune was out goes to the ship after it, and the line about the refusal goes', () => {
    vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    run();
    quality = 120;
    step('step');
    quality = 140;
    step('step');
    expect(said.posted.map((m) => m.quality)).toEqual([120]);
    inside.hear({ type: 'notTuned', text: 'no' });
    expect(said.posted.map((m) => m.quality)).toEqual([120, 140]);
    expect(said.changed.at(-1)).toBe('user');
    Object.assign(inside, { follow: () => undefined });
    inside.hear({ type: 'frame', to: 'tune', frame: {}, over: 0, slow: false } as never);
    expect([said.changed.at(-1), said.tune.at(-1)]).toEqual([null, '']);
  });

  it('another shape still needs a new start', () => {
    run();
    host.design = long;
    step('step');
    expect([said.changed.at(-1), said.posted]).toEqual(['user', []]);
  });

  it('a save that failed is told over the ship, and in the status bar afterwards, unless another began', () => {
    run();
    play.saidElsewhere('The disk is full.', 'problem');
    play.saidElsewhere('Saved.', 'note');
    expect(said.hud).toEqual(['The disk is full.']);
    play.leave('back');
    expect(said.status.at(-1)).toBe('The disk is full.');
    play.enter();
    run();
    play.saidElsewhere('The disk is full.', 'problem');
    play.problemOver();
    play.leave('back');
    expect(said.status.at(-1)).toBe('');
  });

  it('F1 opens the list of keys over the ship, which stands still, and gives it the keys back as it closes', () => {
    vi.stubGlobal('requestAnimationFrame', () => 0);
    run();
    const press = (code: string): boolean => {
      let eaten = false;
      play.keyDown({ code, key: code, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, repeat: false, preventDefault: () => (eaten = true) } as never, null);
      return eaten;
    };
    const now = (): unknown[] => [inside.state, said.list.at(-1), document.body.dataset.wholeKeys];
    press('F1');
    expect(now()).toEqual(['paused', true, '']);
    expect([press('PageDown'), press('KeyW')]).toEqual([false, true]); // the list scrolls, and no other key goes on
    expect(now()).toEqual(['paused', true, '']);
    press('Escape');
    expect(now()).toEqual(['running', false, undefined]);
    press('F1');
    play.leave('back');
    expect(now()).toEqual(['off', false, undefined]);
  });

  it("asks the ship for no step before its shaders are built, its ground is there and two pictures follow each other closely; a key held all along walks then", async () => {
    let next: ((t: number) => void) | null = null;
    vi.stubGlobal('requestAnimationFrame', (f: (t: number) => void) => ((next = f), 1));
    const picture = (t: number): void => {
      const f = next;
      next = null;
      f?.(t);
    };
    run();
    const r = inside.now as { world: unknown; wishes: unknown };
    const world = { here: false, waits: () => undefined, beginPictures: () => undefined, end: () => undefined };
    const down: string[] = [];
    r.world = world;
    r.wishes = { clear: () => undefined, down: (code: string) => void down.push(code) };
    let drawn = 0;
    const begun: number[] = [];
    Object.assign(inside, { state: 'starting', bringAbout: () => null, picture: () => void drawn++, goRound: () => void begun.push(drawn) });
    Object.assign(document, { hasFocus: () => true });
    let built!: () => void;
    (inside as unknown as { open(r: unknown, programs: Promise<void>): void }).open(r, new Promise<void>((done) => (built = done)));
    const key = (code: string, action: string): void => play.keyDown({ code, key: code, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, repeat: false, preventDefault: () => undefined } as never, action as never);
    key('KeyW', 'preview.forward');
    key('KeyS', 'preview.back');
    play.keyUp({ code: 'KeyS', key: 's', preventDefault: () => undefined } as never);
    picture(0);
    built();
    await Promise.resolve();
    picture(10);
    expect([drawn, inside.state]).toEqual([0, 'starting']);
    world.here = true;
    for (const t of [20, 400, 416]) picture(t);
    expect([drawn, inside.state, begun, down, said.posted]).toEqual([2, 'running', [2], ['KeyW'], []]);
  });

  it('a graphics card that started over ends it, in words', () => {
    run();
    canvas.fire('webglcontextrestored', {});
    expect([play.on, said.status.at(-1)]).toEqual([false, TEXT.preview.graphicsLost]);
  });
});

describe('another target in the old one\'s place', () => {
  const pose = (part: number): PreviewPose => ({ part, starts: [0], matrices: [] });

  it('has none of its turrets\' turns', () => {
    const view = new EnemyView();
    view.pose([pose(4), pose(9)]);
    view.clear();
    view.pose([pose(9)]);
    const turned: number[] = [];
    view.dress({ pose: (p: PreviewPose) => turned.push(p.part), lower: () => undefined } as unknown as OtherShip, null);
    expect(turned).toEqual([9]);
  });

  it('is told with its first frame, and a refused one is not', () => {
    const out: PreviewSays[] = [];
    let refused: string | null = null;
    const calls = { enter: () => ({ run: 1 }), target: () => ({ refused, frame: {}, picture: null, transfer: [] }) } as unknown as PreviewCalls;
    const runner = new PreviewRunner({ calls, now: () => 0, post: (m) => out.push(m) });
    runner.handle({ type: 'enter' } as never);
    const load = (): unknown => {
      out.length = 0;
      runner.handle({ type: 'target' } as never);
      return out.map((m) => [m.type, 'another' in m]);
    };
    expect(load()).toEqual([['frame', true], ['targeted', false]]);
    refused = 'A building.';
    expect(load()).toEqual([['frame', false], ['targeted', false]]);
  });

  it('a cloak that hides it is taken from each frame', () => {
    const view = new EnemyView();
    const lies = Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
    const frame = (now: number, hidden: boolean): never => ({ now, fight: { enemy: { hidden, gear: [], gearStates: [], shows: null, flying: { trail: false, ship: lies, shipBefore: lies } } } }) as never;
    const seen = [true, false].map((h, i) => (view.take(frame(i * 10, h)), view.hidden));
    expect(seen).toEqual([true, false]);
  });
});

it("Tune's question takes the first Esc, before the list under it, and a new step takes off that nothing was left to undo", () => {
  const dom = installFakeDom();
  try {
    const took: string[] = [];
    let ask!: (change: () => void) => void;
    const tune = new TunePanel({
      parent: document.createElement('div'),
      make: (o) => ((ask = o.beforeModule), { element: document.createElement('div'), changes: document.createElement('div'), key: () => (took.push('list'), true), busy: () => false, beforeUndo: () => Promise.resolve(), dispose: () => undefined }),
      host: () => null as never, keymap: () => [], startOver: () => undefined, undo: () => undefined, redo: () => undefined, enemyStays: () => false,
    });
    tune.show();
    const inside = tune as unknown as { asking: unknown; told: { textContent: string } };
    (tune as unknown as { root: { querySelector: unknown } }).root.querySelector = () => ({ after: () => undefined });
    ask(() => undefined);
    const esc = { code: 'Escape' } as KeyboardEvent;
    expect([tune.key(esc), inside.asking, took]).toEqual([true, null, []]);
    tune.key(esc);
    expect(took).toEqual(['list']);
    tune.say(TEXT.play.tune.noUndo);
    tune.stepped();
    expect(inside.told.textContent).toBe('');
    tune.say('a line of the sliders');
    tune.stepped();
    expect(inside.told.textContent).toBe('a line of the sliders');
  } finally {
    dom.restore();
  }
});

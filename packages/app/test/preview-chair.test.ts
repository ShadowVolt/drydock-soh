// SPDX-License-Identifier: MIT
// A command seat as another station, on the page's side: the game's keys for it in both sets, and the buttons at the right edge of the view.
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { PreviewChair, PreviewPanelKind, PreviewPrompt, PreviewSeat } from '@drydock-soh/core-rs';
import { CHAIR_ACTION, CHAIR_KINDS, seatOf, SideButtons, sideEntries, type SideDoes } from '../src/renderer/preview/side-buttons';
import { SeatedHands } from '../src/renderer/preview/stations-view';
import { actionFor, clashes, keymapOf, type KeySet } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const S = TEXT.preview.side;

const SETS: readonly KeySet[] = ['classic', 'modern'];
const seat = (kind: PreviewPanelKind, cannot: Partial<Record<PreviewPanelKind, PreviewChair['cannot']>> = {}): PreviewSeat => ({ station: 7, kind, panel: null, chair: CHAIR_KINDS.map((k) => ({ kind: k, cannot: cannot[k] ?? null })), camera: null });

const at = (seat: PreviewSeat | null, prompts: readonly PreviewPrompt[] = [], suitLight = false) => sideEntries({ seat, prompts, suitLight });
const chairs = (s: PreviewSeat | null) => at(s).filter((e) => e.does.kind === 'become');

afterEach(() => vi.unstubAllGlobals());

describe('a command seat as another station', () => {
  // By hand from s_PersonDefaults, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:321-350. The Modern set has none of them otherwise.
  it("has the game's keys in both sets, which clash with nothing at a command seat", () => {
    for (const set of SETS) {
      const got = ['KeyC', 'KeyE', 'KeyF', 'KeyH', 'KeyN', 'KeyS', 'KeyD'].map((code) => actionFor({ code, ctrl: false, shift: false, alt: true }, ['command'], keymapOf(set)));
      expect(got, set).toEqual(CHAIR_KINDS.map((k) => CHAIR_ACTION[k]));
      expect(clashes(keymapOf(set)), set).toEqual([]);
    }
  });

  it('is asked for once', () => {
    const hands = new SeatedHands();
    hands.become('helm');
    expect(hands.take(0).becomes).toBe('helm');
    expect(hands.take(0).becomes).toBeUndefined();
  });

  it('lets go of what is held as it changes, and not while it stays', () => {
    expect(seatOf(seat('helm'))).toBe(seatOf(seat('helm', { sensors: 'noCrew' })));
    expect(new Set([null, seat('helm'), seat('command'), { ...seat('helm'), station: 8 }].map(seatOf)).size).toBe(4);
  });
});

describe('the buttons at the right edge', () => {
  it("are the game's in its order, the one shown marked and the others with why not", () => {
    const all = chairs(seat('sensors', { engineer: 'noCrew', fireControl: 'noBay', shields: 'noStation', sensors: 'noCrew' }));
    const t = TEXT.preview.side.cannot;
    expect(all.map((e) => e.words)).toEqual([S.chair.command, S.chair.engineer, S.chair.fireControl, S.chair.helm, S.chair.navigation, S.chair.sensors, S.chair.shields]);
    expect(all.filter((e) => e.on).map((e) => e.id)).toEqual(['as-sensors']);
    expect(all.map((e) => e.why)).toEqual([null, t.noCrew.engineer, t.noBay, null, null, null, t.noStation.shields]);
    expect([chairs(null), chairs({ station: 3, kind: 'helm', panel: null, chair: [], camera: null })]).toEqual([[], []]);
  });

  // By hand from DaPerson::EnumViewControls and DaSc::EnumViewPanelControls.
  it('have what else can be done there, in the order of the game', () => {
    const words = (...a: Parameters<typeof at>) => at(...a).map((e) => e.words);
    const door: PreviewPrompt = { kind: 'door', part: 4, open: false, locked: true, jammed: false, lift: null, byUse: false };
    const lights = (brighter: boolean, darker: boolean): PreviewPrompt => ({ kind: 'lights', room: 'Bridge', brighter, darker });
    const stations = [S.chair.command, S.chair.engineer, S.chair.fireControl, S.chair.helm, S.chair.navigation, S.chair.sensors, S.chair.shields];
    expect(words({ ...seat('command'), camera: true }, [lights(true, true), door])).toEqual([S.door, S.unlock, S.headlight, S.hullDoors, ...stations, S.next, S.previous, S.camera, S.bright, S.dark, S.lightOn]);
    expect(words({ ...seat('command'), camera: false })).toEqual([S.headlight, S.hullDoors, ...stations, S.camera, S.lightOn]);
    expect(words(seat('helm'), [], true)).toEqual([...stations, S.lightOff]);
    expect([words(null, [lights(true, false)]), words(null, [lights(false, true)])]).toEqual([[S.dim, S.lightOn], [S.dim, S.lightOn]]);
    const lift = at(null, [{ kind: 'lift', part: 9, stops: ['Bridge', 'Hold'], at: 'Hold' }]).slice(0, 2);
    expect(lift.map((e) => [e.words, e.on, e.digit, e.does])).toEqual([['Bridge', false, 1, { kind: 'wish', does: { kind: 'lift', part: 9, stop: 'Bridge' } }], ['Hold', true, 2, { kind: 'wish', does: { kind: 'lift', part: 9, stop: 'Hold' } }]]);
  });

  it('press what can be had, and nothing that is gray', () => {
    const dom = installFakeDom();
    vi.stubGlobal('HTMLElement', FakeEl);
    try {
      const pressed: SideDoes[] = [];
      const parent = document.createElement('div');
      const side = new SideButtons({ parent, keymap: () => keymapOf('classic'), picture: () => Promise.resolve(null), hears: () => true, press: (does) => void pressed.push(does) });
      side.show(chairs(seat('command', { engineer: 'noCrew' })));
      const buttons = (parent.querySelector('.preview-side') as unknown as FakeEl).children[0]!.children;
      for (const b of buttons) (b as unknown as HTMLElement).click();
      expect(pressed).toEqual(['command', 'fireControl', 'helm', 'navigation', 'sensors', 'shields'].map((as) => ({ kind: 'become', as })));
      expect((buttons[3] as FakeEl).text()).toContain(`${TEXT.keys.alt}+H`);
    } finally {
      dom.restore();
    }
  });
});

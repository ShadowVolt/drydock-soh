// SPDX-License-Identifier: MIT
// The bar of Play: what the keys do, to click, while the cursor is free. Setting, Ship and Crew open a menu; Fight and Tune open their
// window; Leave leaves. Each entry shows its key and how it stands now, which a key that turns something over can't: at a station the
// same key is the station's, and the crew may have changed the thing first.
//
// Prior art: a simulator's menu bar, there as the mouse is let go; the menu pattern of the ARIA practices for the keys.
import type { PreviewPanelKind, PreviewSetting } from '@drydock-soh/core-rs';
import { sameChord, withKeys, type ActionId, type Binding } from '../../shared/keys';
import { PLAY_SETTINGS } from '../../shared/play-start';
import { TEXT } from '../../shared/text';
import type { CloudChoice, PlanetChoice } from '../../shared/ipc';
import { icon } from '../icons';
import { CLOUDS, PLANETS, type PlanetsPatch } from './planet-rows';

export type PlayWindowId = 'crew' | 'mission' | 'units' | 'fight' | 'tune';

/** How things stand, as the last picture had them. */
export interface BarState {
  readonly setting: PreviewSetting;
  /** How the planets are drawn, as the user chose it. */
  readonly planets: PlanetChoice;
  readonly clouds: CloudChoice;
  /** The ship has power, from its plant or by Drydock's switch; and whether the switch is on. */
  readonly power: boolean;
  readonly powerOn: boolean;
  /** null: there is no gear. */
  readonly gearDown: boolean | null;
  /** What the light switch of the room they are in can still do. */
  readonly brighter: boolean;
  readonly darker: boolean;
  readonly suitLight: boolean;
  /** The chat of the crew is on. */
  readonly chat: boolean;
  readonly open: PlayWindowId | null;
  /** The panel they sit at, whose keys go before the bar's. */
  readonly seated: PreviewPanelKind | null;
}

export interface BarDeps {
  readonly parent: HTMLElement;
  keymap(): readonly Binding[];
  setting(s: PreviewSetting): void;
  planets(patch: PlanetsPatch): void;
  power(): void;
  gear(): void;
  roomLights(brighter: boolean): void;
  suitLight(): void;
  window(which: PlayWindowId): void;
  chat(): void;
  leave(): void;
  /** Whether there are sliders to tune with. */
  readonly tunes: boolean;
}

interface Entry {
  readonly id: string;
  readonly words: string;
  /** The title of the part of the menu it is in, over the first of each. */
  readonly part?: string;
  /** The key that does the same. */
  readonly action: ActionId | null;
  readonly run: () => void;
  /** 'radio' and 'check' say how they stand by `on`; left out, the entry is pressed once each time. */
  readonly role?: 'radio' | 'check';
  /** It opens a window, which the menu must not lie over. */
  readonly opens?: boolean;
  on?(s: BarState): boolean;
  /** Why it can't be done now; null when it can. */
  off?(s: BarState): string | null;
}

type MenuId = 'setting' | 'ship' | 'crew';

export class PlayBar {
  private readonly root: HTMLElement;
  private readonly heads = new Map<string, HTMLButtonElement>();
  private menu: { readonly id: MenuId; readonly el: HTMLElement; readonly items: readonly { readonly e: Entry; readonly el: HTMLButtonElement }[] } | null = null;
  private state: BarState | null = null;
  private shown = '';

  constructor(private readonly d: BarDeps) {
    const t = TEXT.play.bar;
    const root = document.createElement('div');
    root.className = 'play-bar';
    root.dataset.playControls = '';
    root.setAttribute('role', 'toolbar');
    root.setAttribute('aria-label', t.title);
    root.hidden = true;
    root.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the ship
    root.addEventListener('keydown', (e) => this.key(e));
    this.root = root;
    this.head('setting', t.setting, 'preview.setting', () => this.toggle('setting'), true);
    this.head('ship', t.ship, null, () => this.toggle('ship'), true);
    this.head('crew', t.crew, null, () => this.toggle('crew'), true);
    this.head('fight', t.fight, 'preview.fight', () => d.window('fight'));
    if (d.tunes) this.head('tune', t.tune, 'preview.tune', () => d.window('tune'));
    this.head('leave', t.leave, 'preview.leave', () => d.leave());
    d.parent.append(root);
  }

  /** Seen while the cursor is free, and gone while the mouse is the ship's. */
  show(on: boolean): void {
    if (!on) this.closeMenu();
    this.root.hidden = !on;
    if (!on) return;
    this.name();
    this.shown = ''; // nothing was drawn while it was out of sight
    if (this.state) this.update(this.state);
  }

  get menuOpen(): boolean {
    return this.menu !== null;
  }

  /** Before Esc closes a window: a menu that is open. True when there was one. */
  closeMenu(): boolean {
    const m = this.menu;
    if (!m) return false;
    this.menu = null;
    const inside = m.el.contains(document.activeElement);
    m.el.remove();
    const head = this.heads.get(m.id);
    head?.setAttribute('aria-expanded', 'false');
    if (inside) head?.focus();
    return true;
  }

  /** Tab, with nothing chosen yet: the keys go to the bar. */
  focus(): void {
    this.heads.values().next().value?.focus();
  }

  update(s: BarState): void {
    this.state = s;
    if (this.root.hidden) return;
    const what = JSON.stringify(s);
    if (what === this.shown) return;
    this.shown = what;
    for (const w of ['fight', 'tune'] as const) this.heads.get(w)?.setAttribute('aria-pressed', String(s.open === w));
    this.drawMenu();
  }

  end(): void {
    this.closeMenu();
    this.root.remove();
  }

  private head(id: string, words: string, action: ActionId | null, run: () => void, menu = false): void {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.bar = id;
    b.tabIndex = this.heads.size === 0 ? 0 : -1;
    b.append(words);
    if (action !== null) b.dataset.action = action;
    if (menu) {
      b.append(icon('chevron-down'));
      b.setAttribute('aria-haspopup', 'menu');
      b.setAttribute('aria-expanded', 'false');
    } else if (id !== 'leave') b.setAttribute('aria-pressed', 'false');
    b.addEventListener('click', () => {
      if (!menu) this.closeMenu();
      run();
    });
    // With one menu open the pointer goes through the others, as in any menu bar.
    if (menu) b.addEventListener('pointerenter', () => {
      if (this.menu && this.menu.id !== id) this.toggle(id as MenuId);
    });
    this.heads.set(id, b);
    this.root.append(b);
  }

  /** The keys of the buttons that have one, as the user has them now. */
  private name(): void {
    for (const b of this.heads.values()) {
      const action = b.dataset.action as ActionId | undefined;
      b.title = action === undefined ? '' : withKeys(`{key:${action}}`, this.d.keymap());
    }
  }

  private toggle(id: MenuId): void {
    if (this.menu?.id === id) return void this.closeMenu();
    const typed = document.activeElement instanceof HTMLElement && this.root.contains(document.activeElement);
    this.closeMenu();
    const head = this.heads.get(id)!;
    const el = document.createElement('div');
    el.className = 'play-menu';
    el.setAttribute('role', 'menu');
    el.setAttribute('aria-label', head.textContent ?? '');
    const items = this.entries(id).map((e) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.tabIndex = -1;
      b.dataset.entry = e.id;
      b.setAttribute('role', e.role === 'radio' ? 'menuitemradio' : e.role === 'check' ? 'menuitemcheckbox' : 'menuitem');
      b.addEventListener('click', () => {
        if (this.state && e.off?.(this.state)) return;
        if (e.opens) this.closeMenu(); // all else stays there, to be seen turned over or pressed again
        e.run();
      });
      return { e, el: b };
    });
    let part: string | undefined;
    for (const { e, el: b } of items) {
      if (e.part !== undefined) b.setAttribute('aria-label', `${e.part}: ${e.words}`);
      if (e.part !== undefined && e.part !== part) {
        const title = document.createElement('div');
        title.className = 'part';
        title.setAttribute('role', 'presentation');
        title.textContent = e.part;
        el.append(title);
      }
      part = e.part;
      el.append(b);
    }
    this.root.append(el);
    el.style.left = `${head.offsetLeft}px`;
    head.setAttribute('aria-expanded', 'true');
    this.menu = { id, el, items };
    this.drawMenu();
    if (typed) items[0]?.el.focus();
  }

  private drawMenu(): void {
    const s = this.state;
    if (!this.menu || !s) return;
    for (const { e, el } of this.menu.items) {
      const on = e.on?.(s) ?? false;
      const why = e.off?.(s) ?? null;
      if (e.role) el.setAttribute('aria-checked', String(on));
      el.setAttribute('aria-disabled', String(why !== null));
      el.title = why ?? '';
      const mark = document.createElement('span');
      mark.className = 'mark';
      if (on) mark.append(e.role === 'radio' ? '●' : '✓');
      const words = document.createElement('span');
      words.textContent = e.words;
      const key = document.createElement('span');
      key.className = 'key';
      key.textContent = this.keyOf(e.action, s.seated);
      el.replaceChildren(mark, words, key);
    }
  }

  /** The key of `action`; none where the station they sit at has it for itself. */
  private keyOf(action: ActionId | null, seated: PreviewPanelKind | null): string {
    const row = action === null ? undefined : this.d.keymap().find((b) => b.action === action && b.context === 'preview');
    const chord = row?.chords[0];
    if (!row || !chord) return '';
    if (this.d.keymap().some((b) => b.context === seated && b.chords.some((c) => sameChord(c, chord)))) return '';
    return withKeys(`{key:${action}}`, [{ ...row, chords: [chord] }]);
  }

  private entries(id: MenuId): readonly Entry[] {
    const t = TEXT.play.bar;
    const d = this.d;
    if (id === 'setting') {
      const radio = (e: Omit<Entry, 'action' | 'role'>): Entry => ({ ...e, action: null, role: 'radio' });
      return [
        ...PLAY_SETTINGS.map((v) => radio({ id: v, words: TEXT.preview.setting[v], part: t.place, on: (s) => s.setting === v, run: () => d.setting(v) })),
        ...CLOUDS.map((v) => radio({ id: `clouds-${v}`, words: TEXT.prefs.previewCloudKinds[v], part: t.clouds, on: (s) => s.clouds === v, run: () => d.planets({ previewClouds: v }) })),
        ...PLANETS.map((v) => radio({ id: `planets-${v}`, words: TEXT.prefs.previewPlanetLevels[v], part: t.planets, on: (s) => s.planets === v, run: () => d.planets({ previewPlanets: v }) })),
      ];
    }
    if (id === 'crew') {
      const window = (w: PlayWindowId, words: string, action: ActionId): Entry => ({ id: w, words, action, role: 'check', opens: true, on: (s) => s.open === w, run: () => d.window(w) });
      return [window('crew', t.crewList, 'preview.crew'), window('mission', t.mission, 'preview.mission'), window('units', t.units, 'preview.units'), { id: 'chat', words: t.chat, action: 'preview.chat', role: 'check', on: (s) => s.chat, run: () => d.chat() }];
    }
    return [
      // The plant gives power whatever the switch says, and then there is nothing for it to do.
      { id: 'power', words: t.power, action: 'preview.power', role: 'check', on: (s) => s.power, off: (s) => (s.power && !s.powerOn ? t.plantRuns : null), run: () => d.power() },
      { id: 'gear', words: t.gear, action: 'preview.gear', role: 'check', on: (s) => s.gearDown === true, off: (s) => (s.gearDown === null ? TEXT.preview.said.noGear : null), run: () => d.gear() },
      { id: 'brighter', words: t.brighter, action: 'preview.brighter', off: (s) => (s.brighter ? null : t.noBrighter), run: () => d.roomLights(true) },
      { id: 'darker', words: t.darker, action: 'preview.darker', off: (s) => (s.darker ? null : t.noDarker), run: () => d.roomLights(false) },
      { id: 'suit', words: t.suitLight, action: 'preview.light', role: 'check', on: (s) => s.suitLight, run: () => d.suitLight() },
    ];
  }

  /** The arrows go along the bar, and up and down in its menu. */
  private key(e: KeyboardEvent): void {
    const heads = [...this.heads.values()];
    const at = heads.indexOf(document.activeElement as HTMLButtonElement);
    const items = this.menu?.items.map((i) => i.el) ?? [];
    const inMenu = items.indexOf(document.activeElement as HTMLButtonElement);
    const to = (list: readonly HTMLButtonElement[], from: number, by: number): void => list[(from + by + list.length) % list.length]?.focus();
    if (e.code === 'ArrowDown' || e.code === 'ArrowUp') {
      const by = e.code === 'ArrowDown' ? 1 : -1;
      if (inMenu >= 0) to(items, inMenu, by);
      else if (at >= 0 && heads[at]!.getAttribute('aria-haspopup')) {
        if (this.menu?.id !== heads[at]!.dataset.bar) this.toggle(heads[at]!.dataset.bar as MenuId);
        else items[by > 0 ? 0 : items.length - 1]?.focus();
      }
    } else if (e.code === 'ArrowLeft' || e.code === 'ArrowRight') {
      const by = e.code === 'ArrowRight' ? 1 : -1;
      const from = inMenu >= 0 ? heads.findIndex((h) => h.dataset.bar === this.menu!.id) : at;
      const wasOpen = this.menu !== null;
      this.closeMenu();
      to(heads, from, by);
      const next = document.activeElement as HTMLButtonElement;
      if (wasOpen && next.getAttribute('aria-haspopup')) this.toggle(next.dataset.bar as MenuId);
    } else if (e.code === 'Home') heads[0]?.focus();
    else if (e.code === 'End') heads.at(-1)?.focus();
    else return;
    e.preventDefault();
  }
}

/** The keys that a control of Play's own takes while it has them: they press it or go through it, and reach neither ship nor walker. */
const CONTROL_KEYS = /^(Enter|NumpadEnter|Space|Tab|Home|End|PageUp|PageDown|Arrow(Up|Down|Left|Right))$/;

/** Whether the key belongs to the control it was pressed on: one of the bar's, the tuning panel's or the guide's. */
export function controlTakes(e: Pick<KeyboardEvent, 'code' | 'target'>): boolean {
  return CONTROL_KEYS.test(e.code) && e.target instanceof Element && e.target.closest('[data-play-controls], #guide') !== null;
}

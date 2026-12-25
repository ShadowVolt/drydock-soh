// SPDX-License-Identifier: MIT
// The choices before the start, under the arrow beside Play: where the ship is, where one stands, how good its parts are, and another ship
// to fight. Each counts at once and stays for the next start, so that Play alone begins as last time. It is no question: Esc, a press
// elsewhere or Play closes it.
import * as api from '@drydock-soh/core/api';
import type { PreviewBehaves } from '@drydock-soh/core-rs';
import { PLAY_SETTINGS, PLAY_STANDS, type PlayStands } from '../../shared/play-start';
import { TEXT } from '../../shared/text';
import type { PickedTarget } from '../preview/fight-panel';
import type { DocumentHost } from '../worker-host';
import type { CloudChoice, PlanetChoice } from '../../shared/ipc';
import { CLOUDS, PLANETS, type PlanetsPatch } from './planet-rows';
import { BEHAVES, FIRST_RANGE_M, QUALITIES, RANGES_M, type ChosenEnemy, type StartChoices } from './start';

export interface ChoicesPanelDeps {
  readonly start: StartChoices;
  host(): DocumentHost;
  /** How the planets are drawn, as saved; and the saving. */
  planets(): { readonly previewPlanets: PlanetChoice; readonly previewClouds: CloudChoice };
  savePlanets(patch: PlanetsPatch): void;
  /** The system's open dialog for the other ship. */
  pick(): Promise<PickedTarget>;
  play(): void;
  /** What went wrong with the ship's quality, for the status bar. */
  refused(err: unknown): void;
}

/** What is left of a design's part quality typed into the field: a whole number from 1 to 255, or null. */
export function qualityTyped(text: string): number | null {
  const n = Number(text);
  return text.trim() !== '' && Number.isInteger(n) && n >= 1 && n <= 255 ? n : null;
}

/** What is said under the choices, where one has no effect with the others. */
export function startNotes(setting: string, stands: PlayStands, enemy: Pick<ChosenEnemy, 'behaves'> | null): string[] {
  const t = TEXT.play.choices;
  // A ship with a crew puts both in open space whatever the start (rust: preview/fight/places.rs).
  if (enemy && enemy.behaves !== 'standsStill') return [t.openSpace, t.ready];
  return [...(enemy ? [t.ready] : []), ...(setting === 'air' && stands !== 'aboard' ? [t.noStandInAir] : [])];
}

export class ChoicesPanel {
  private root: HTMLElement | null = null;
  private arrow: HTMLElement | null = null;
  /** Who had the keys before. */
  private had: HTMLElement | null = null;
  private refused: string | null = null;
  private picking = false;
  /** Chosen here since it opened. */
  private looked: PlanetsPatch = {};
  private offs: (() => void)[] = [];

  constructor(private readonly d: ChoicesPanelDeps) {}

  get open(): boolean {
    return this.root !== null;
  }

  toggle(arrow: HTMLElement): void {
    if (this.root) return this.close('arrow');
    this.arrow = arrow;
    this.had = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    this.refused = null;
    this.looked = {};
    const root = document.createElement('div');
    root.className = 'play-choices';
    root.setAttribute('role', 'dialog');
    root.setAttribute('aria-label', TEXT.play.choices.title);
    this.root = root;
    const at = arrow.getBoundingClientRect();
    root.style.top = `${Math.round(at.bottom)}px`;
    root.style.maxHeight = `calc(100vh - ${Math.round(at.bottom) + 8}px)`;
    document.body.append(root);
    arrow.setAttribute('aria-expanded', 'true');
    // The keys are the panel's while it has them, but for the function keys: F5 starts from here too.
    root.addEventListener('keydown', (e) => {
      if (/^F\d+$/.test(e.code)) return;
      e.stopPropagation();
      if (e.code !== 'Escape') return;
      e.preventDefault();
      this.close('arrow');
    });
    const outside = (e: Event): void => {
      if (e.target instanceof Node && !root.contains(e.target) && !arrow.contains(e.target)) this.close();
    };
    window.addEventListener('pointerdown', outside, true);
    this.offs = [() => window.removeEventListener('pointerdown', outside, true), this.d.host().onChange(() => this.showQuality())];
    this.draw();
    root.querySelector<HTMLElement>('input:checked')?.focus();
  }

  /** `keys`: whom they go to, the arrow or whoever had them before. Left out, whoever was pressed. */
  close(keys?: 'arrow' | 'before'): void {
    if (!this.root) return;
    // Play by F5, with a quality still being typed: leaving the field takes it in, so the ship starts with it.
    if (keys === 'before' && document.activeElement instanceof HTMLElement && this.root.contains(document.activeElement)) document.activeElement.blur();
    for (const off of this.offs.splice(0)) off();
    this.root.remove();
    this.root = null;
    this.arrow?.setAttribute('aria-expanded', 'false');
    if (keys === 'arrow') this.arrow?.focus();
    else if (keys === 'before' && this.had?.isConnected) this.had.focus({ preventScroll: true });
  }

  private draw(): void {
    const root = this.root;
    if (!root) return;
    const t = TEXT.play.choices;
    const { start } = this.d;
    // The control that had the keys has them again: a choice draws all anew.
    const had = document.activeElement instanceof HTMLElement && root.contains(document.activeElement) ? document.activeElement.dataset.at : undefined;
    const { setting, stands } = start.now;
    const now = { ...this.d.planets(), ...this.looked };
    const rows: HTMLElement[] = [
      this.radios('setting', t.setting, PLAY_SETTINGS.map((v) => ({ v, words: TEXT.preview.setting[v] })), setting, (v) => start.set({ setting: v })),
      this.radios('stands', t.stands, PLAY_STANDS.map((v) => ({ v, words: t.standing[v] })), stands, (v) => start.set({ stands: v })),
      this.radios('clouds', t.clouds, CLOUDS.map((v) => ({ v, words: TEXT.prefs.previewCloudKinds[v] })), now.previewClouds, (v) => this.look({ previewClouds: v })),
      this.radios('planets', t.planets, PLANETS.map((v) => ({ v, words: TEXT.prefs.previewPlanetLevels[v] })), now.previewPlanets, (v) => this.look({ previewPlanets: v })),
      this.quality(),
      ...this.enemy(),
      ...startNotes(setting, stands, start.enemy).map((text) => line('note', text)),
    ];
    const go = button(TEXT.play.name, 'go', () => {
      this.close('before'); // and Play gives them back to the same on leaving
      this.d.play();
    });
    go.className = 'go';
    root.replaceChildren(...rows, go);
    if (had !== undefined) root.querySelector<HTMLElement>(`[data-at="${had}"]`)?.focus();
  }

  /** Counts at once, before the setting has come back. */
  private look(patch: PlanetsPatch): void {
    this.looked = { ...this.looked, ...patch };
    this.d.savePlanets(patch);
  }

  private radios<V extends string>(name: string, title: string, all: readonly { readonly v: V; readonly words: string }[], now: V, set: (v: V) => void): HTMLElement {
    const box = document.createElement('fieldset');
    const legend = document.createElement('legend');
    legend.textContent = title;
    box.append(legend);
    for (const { v, words } of all) {
      const label = document.createElement('label');
      const input = document.createElement('input');
      input.type = 'radio';
      input.name = `play-${name}`;
      input.value = v;
      input.checked = v === now;
      input.dataset.at = `${name}-${v}`;
      input.addEventListener('change', () => {
        set(v);
        this.draw();
      });
      label.append(input, words);
      box.append(label);
    }
    return box;
  }

  /** The quality kept beside the design, which the Systems tab's figures are worked out at: the ship plays with it. */
  private quality(): HTMLElement {
    const t = TEXT.play.choices;
    const input = document.createElement('input');
    input.type = 'number';
    input.min = '1';
    input.max = '255';
    input.dataset.at = 'quality';
    input.value = String(api.qualityOf(this.d.host().companion));
    input.addEventListener('change', () => {
      const q = qualityTyped(input.value);
      if (q === null) return this.showQuality(true);
      this.d.host().companionEdit(api.setQuality(q)).catch((err: unknown) => {
        this.d.refused(err);
        this.showQuality(true);
      });
    });
    return field(t.quality, input, t.qualityTip);
  }

  private showQuality(typed = false): void {
    const input = this.root?.querySelector<HTMLInputElement>('[data-at="quality"]');
    if (input && (typed || document.activeElement !== input)) input.value = String(api.qualityOf(this.d.host().companion));
  }

  private enemy(): HTMLElement[] {
    const t = TEXT.play.choices;
    const { start } = this.d;
    const e = start.enemy;
    const set = (patch: Partial<ChosenEnemy>): void => {
      if (start.enemy) start.enemy = { ...start.enemy, ...patch };
      this.draw();
    };
    const pick = button(e ? t.anotherEnemy : t.pickEnemy, 'pick', () => void this.choose());
    pick.disabled = this.picking;
    const head = document.createElement('div');
    head.className = 'enemy';
    const title = line('title', t.enemy);
    head.append(title, ...(e ? [line('name', e.name)] : []), pick);
    if (e) {
      head.append(
        button(t.noEnemy, 'remove', () => {
          start.enemy = null;
          this.draw();
          this.root?.querySelector<HTMLElement>('[data-at="pick"]')?.focus();
        }),
      );
    }
    const refused = this.refused === null ? [] : [line('problem', this.refused)];
    if (!e) return [head, ...refused];
    const f = TEXT.preview.enemy;
    return [
      head,
      ...refused,
      field(t.does, select('does', BEHAVES.map((b) => [b, sentence(f.behaves[b])]), e.behaves, (v) => set({ behaves: v as PreviewBehaves }))),
      field(t.enemyQuality, select('enemy-quality', QUALITIES.map((q) => [String(q), q === null ? t.ownQuality : String(q)]), String(e.quality), (v) => set({ quality: v === 'null' ? null : Number(v) }))),
      field(t.range, select('range', RANGES_M.map((m) => [String(m), t.meters(m.toLocaleString('en-US'))]), String(e.rangeM), (v) => set({ rangeM: Number(v) }))),
    ];
  }

  private async choose(): Promise<void> {
    this.picking = true;
    try {
      const picked = await this.d.pick();
      this.refused = picked && 'refused' in picked ? picked.refused : null;
      const was = this.d.start.enemy;
      if (picked && 'bytes' in picked) this.d.start.enemy = { behaves: was?.behaves ?? BEHAVES[0]!, quality: was?.quality ?? null, rangeM: was?.rangeM ?? FIRST_RANGE_M, name: picked.name, bytes: picked.bytes };
    } finally {
      this.picking = false;
      this.draw();
    }
  }
}

const sentence = (s: string): string => s.charAt(0).toUpperCase() + s.slice(1);

function line(cls: string, text: string): HTMLElement {
  const p = document.createElement('p');
  p.className = cls;
  p.textContent = text;
  return p;
}

function button(text: string, at: string, run: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.textContent = text;
  b.dataset.at = at;
  b.addEventListener('click', run);
  return b;
}

function field(words: string, control: HTMLElement, tip = ''): HTMLElement {
  const label = document.createElement('label');
  label.className = 'field';
  label.title = tip;
  const span = document.createElement('span');
  span.textContent = words;
  label.append(span, control);
  return label;
}

function select(at: string, all: readonly (readonly [string, string])[], now: string, set: (v: string) => void): HTMLSelectElement {
  const s = document.createElement('select');
  s.dataset.at = at;
  for (const [value, words] of all) s.add(new Option(words, value, false, value === now));
  s.addEventListener('change', () => set(s.value));
  return s;
}

// SPDX-License-Identifier: MIT
// The Ship section, first in the Systems tab's half of that name: what the game's Design Properties dialog holds of a ship besides its modules
// and volumes. Its name, its description, what kind of ship it is, its streamlining and how it is turned when it lands or is
// put in orbit. What each choice would mean for this ship comes from core (questions.shipPage) with the tab's view; a choice
// that doesn't suit the ship is said, and changed only by the user. Each field is one undo step.
import * as api from '@drydock-soh/core/api';
import { op, type ShipPage } from '@drydock-soh/core-rs';
import { TEXT } from '../../shared/text';
import { el, setText } from './dom';
import { holdsTyped, typedChanged } from '../typed-field';
import { clampCrewCount, NPC_CREW_MAX, NPC_CREW_MIN } from './ship-crew-override';
import { groupDigits } from './volume-rows';

export interface ShipPanelDeps {
  /** Makes the edit as one undo step named `label`; a refusal is said in the status bar. */
  run(label: string, patch: api.DesignPropertiesPatch): Promise<void>;
  /** Shows what an edit would change, while the pointer rests on its choice; null: it left. */
  preview(patch: api.DesignPropertiesPatch | null): void;
  /** The design's minimum quality, a field of this section with its line of help. */
  readonly minQuality: readonly HTMLElement[];
  /** Sets (`0..120`) or clears (`null` = Auto) the ship-wide NPC crew override in one undo step. */
  setNpcCrew?(count: number | null): Promise<void>;
}

interface Choice { readonly button: HTMLButtonElement; readonly figures: HTMLElement; readonly trouble: HTMLElement }

export class ShipPanel {
  readonly element = el('section', 'ship');
  private readonly name = el('input', 'ship-name');
  private readonly nameTrouble = el('p', 'warn ship-name-trouble');
  private readonly description = el('textarea', 'ship-description');
  private readonly structures = new Map<number, Choice>();
  private readonly streamlinings = new Map<number, Choice>();
  private readonly structureOdd = el('p', 'warn');
  private readonly instead = el('button', 'ship-instead');
  private readonly landing = el('select', 'ship-landing');
  private readonly orbit = el('select', 'ship-orbit');
  private readonly npcCrew = el('input', 'ship-npc-crew');
  private readonly npcCrewAuto = el('button', 'ship-crew-auto', TEXT.shipPage.npcCrewAuto);
  private page: ShipPage | null = null;
  private npcCrewValue: number | null = null;
  /** A field holds something typed that the design hasn't got: a name the game wouldn't take. It stays until it is put right or Esc. */
  private typedName = false;
  /** Something is typed in the description since it was last left. */
  private typedDescription = false;
  /** Something is typed in the NPC crew field since it was last left. */
  private typedNpcCrew = false;

  constructor(private readonly deps: ShipPanelDeps) {
    const t = TEXT.shipPage;
    this.element.hidden = true;
    this.name.type = 'text';
    this.name.title = t.nameTip;
    this.name.spellcheck = false;
    this.name.addEventListener('input', () => {
      this.typedName = true;
      this.sayName();
    });
    this.name.addEventListener('change', () => void this.setName());
    this.name.addEventListener('keydown', (e: KeyboardEvent) => {
      if (e.key === 'Enter') this.name.blur();
      else if (e.key === 'Escape') this.putBack(this.name, this.page?.name ?? '');
    });
    this.description.rows = 4;
    this.description.title = t.descriptionTip;
    this.description.addEventListener('input', () => void (this.typedDescription = true));
    this.description.addEventListener('blur', () => void (this.typedDescription = false));
    this.description.addEventListener('change', () => {
      this.typedDescription = false;
      const text = this.description.value;
      if (this.page && text !== this.page.description) void deps.run(t.label.description, { description: text });
    });
    this.description.addEventListener('keydown', (e: KeyboardEvent) => {
      if (e.key === 'Escape') this.putBack(this.description, this.page?.description ?? '');
    });
    // A name the game wouldn't take can't be saved, and the line under it says so.
    holdsTyped(this.name, () => this.typedName && this.page !== null && this.name.value.trim() !== this.page.name && this.troubleOf(this.name.value) === null);
    holdsTyped(this.description, () => this.typedDescription && this.page !== null && this.description.value !== this.page.description);

    const structures = el('div', 'options');
    for (const [name, value] of Object.entries(api.SPACECRAFT_STRUCTURES)) {
      const c = this.choice(name, t.structureIs[value] ?? '', () => this.page?.structure === value, t.label.structure(name), { structure: value });
      this.structures.set(value, c);
      structures.append(c.button);
    }
    this.instead.type = 'button';
    this.instead.addEventListener('click', () => {
      const to = this.page?.structures.find((s) => s.value === this.page?.instead);
      if (to) void deps.run(t.label.structure(to.name), { structure: to.value as api.DesignPropertiesPatch['structure'] });
    });
    const streamlinings = el('div', 'options');
    for (const [name, value] of Object.entries(api.STREAMLINING)) {
      const c = this.choice(name, t.streamliningIs[value] ?? '', () => this.page?.streamlining === value, t.label.streamlining(name), { streamlining: value });
      this.streamlinings.set(value, c);
      streamlinings.append(c.button);
    }
    this.fill(this.landing, api.LANDING_ORIENTATIONS, t.landings, (v, name) => void deps.run(t.label.landing(name), { landingOrientation: v as 0 }));
    this.fill(this.orbit, api.ORBIT_ORIENTATIONS, t.orbits, (v, name) => void deps.run(t.label.orbit(name), { orbitOrientation: v as 0 }));
    this.landing.title = t.landingTip;
    this.orbit.title = t.orbitTip;

    this.npcCrew.type = 'number';
    this.npcCrew.id = 'ship-npc-crew';
    this.npcCrew.min = String(NPC_CREW_MIN);
    this.npcCrew.max = String(NPC_CREW_MAX);
    this.npcCrew.step = '1';
    this.npcCrew.placeholder = t.npcCrewAuto;
    this.npcCrew.title = t.npcCrewTip;
    this.npcCrew.addEventListener('input', () => void (this.typedNpcCrew = true));
    this.npcCrew.addEventListener('blur', () => void (this.typedNpcCrew = false));
    this.npcCrew.addEventListener('change', () => {
      this.typedNpcCrew = false;
      void this.commitNpcCrewInput();
    });
    this.npcCrew.addEventListener('keydown', (e: KeyboardEvent) => {
      if (e.key === 'Enter') this.npcCrew.blur();
      else if (e.key === 'Escape') this.putBackNpcCrew();
    });
    holdsTyped(this.npcCrew, () => {
      if (!this.typedNpcCrew || this.page === null) return false;
      const parsed = this.parseNpcCrewInput();
      return parsed !== 'invalid' && parsed !== this.npcCrewValue;
    });

    this.npcCrewAuto.type = 'button';
    this.npcCrewAuto.title = t.npcCrewTip;
    this.npcCrewAuto.setAttribute('aria-pressed', 'true');
    this.npcCrewAuto.addEventListener('mousedown', () => {
      const saved = this.npcCrewValue === null ? '' : String(this.npcCrewValue);
      if (this.typedNpcCrew || this.npcCrew.value !== saved) {
        this.typedNpcCrew = false;
        this.npcCrew.value = saved;
        typedChanged();
      }
    });
    this.npcCrewAuto.addEventListener('click', () => {
      if (this.npcCrewValue !== null || this.npcCrew.value !== '') {
        this.typedNpcCrew = false;
        void this.commitNpcCrew(null);
      }
    });

    const npcCrewRow = el('div', 'ship-crew-row');
    npcCrewRow.title = t.npcCrewTip;
    const npcCrewLabel = el('label', 'quality-name', t.npcCrew);
    npcCrewLabel.setAttribute('for', this.npcCrew.id);
    npcCrewRow.append(npcCrewLabel, this.npcCrewAuto, this.npcCrew);

    this.element.append(
      el('h3', '', t.head),
      this.row(t.name, this.name), this.nameTrouble,
      this.row(t.description, this.description),
      el('h4', '', t.structure), structures, this.structureOdd, this.instead,
      el('h4', '', t.streamlining), streamlinings,
      this.row(t.landing, this.landing), this.row(t.orbit, this.orbit),
      ...deps.minQuality,
      npcCrewRow,
    );
  }

  /** The name field, picked, for File › Ship Properties. */
  focus(): void {
    this.element.scrollIntoView({ block: 'start' });
    this.name.focus();
    this.name.select();
  }

  /** Another design is shown: what was typed for the last one goes. */
  reset(): void {
    this.typedName = false;
    this.typedDescription = false;
    this.typedNpcCrew = false;
    this.npcCrewValue = null;
    this.npcCrew.value = '';
    this.npcCrewAuto.setAttribute('aria-pressed', 'true');
    this.draw(null);
    typedChanged();
  }

  /** Shows the design's ship-wide NPC crew count override (`0..120`), or `null` for Auto. */
  drawNpcCrew(count: number | null): void {
    this.npcCrewValue = count;
    this.npcCrewAuto.setAttribute('aria-pressed', String(count === null));
    if (!this.typedNpcCrew && document.activeElement !== this.npcCrew) {
      this.npcCrew.value = count === null ? '' : String(count);
    }
  }

  draw(page: ShipPage | null, npcCrew?: number | null): void {
    const t = TEXT.shipPage;
    this.page = page;
    this.element.hidden = page === null;
    if (npcCrew !== undefined) this.drawNpcCrew(npcCrew);
    if (!page) return;
    if (!this.typedName && document.activeElement !== this.name) this.name.value = page.name;
    if (document.activeElement !== this.description) this.description.value = page.description;
    this.sayName();
    for (const s of page.structures) {
      const c = this.structures.get(s.value);
      if (!c) continue;
      this.mark(c, s.value === page.structure);
      setText(c.trouble, s.unfit === null ? '' : t.unfit[s.unfit]);
    }
    // A structure the game's dialog has no entry for (a powerless hull).
    const known = this.structures.has(page.structure);
    this.structureOdd.hidden = known;
    setText(this.structureOdd, known ? '' : t.structureOdd);
    const to = page.structures.find((s) => s.value === page.instead);
    this.instead.hidden = !to;
    setText(this.instead, to ? t.instead(to.name) : '');
    for (const s of page.streamlinings) {
      const c = this.streamlinings.get(s.streamline);
      if (!c) continue;
      this.mark(c, s.streamline === page.streamlining);
      const tons = groupDigits(Math.round(s.massKg / 1000));
      setText(c.figures, page.streamlinings.every((x) => x.massHullKg === 0) ? '' : s.structureHits === null ? t.mass(tons) : t.massAndHits(tons, groupDigits(s.structureHits)));
    }
    const station = page.structure === api.SPACECRAFT_STRUCTURES.Station;
    // As in the game's dialog, only the one that counts for this structure can be set.
    this.pick(this.landing, page.landing, station);
    this.pick(this.orbit, page.orbit, !station);
  }

  // ------------------------------------------------------------------ the fields

  private putBack(field: HTMLInputElement | HTMLTextAreaElement, was: string): void {
    field.value = was;
    if (field === this.name) this.typedName = false;
    else this.typedDescription = false;
    this.sayName();
    field.blur();
    typedChanged();
  }

  private putBackNpcCrew(): void {
    this.typedNpcCrew = false;
    this.npcCrew.value = this.npcCrewValue === null ? '' : String(this.npcCrewValue);
    this.npcCrew.blur();
    typedChanged();
  }

  private parseNpcCrewInput(): number | null | 'invalid' {
    const raw = this.npcCrew.value.trim();
    if (raw === '') return null;
    const n = Number(raw);
    if (!Number.isFinite(n)) return 'invalid';
    return clampCrewCount(n);
  }

  private async commitNpcCrewInput(): Promise<void> {
    const parsed = this.parseNpcCrewInput();
    if (parsed === 'invalid') {
      this.npcCrew.value = this.npcCrewValue === null ? '' : String(this.npcCrewValue);
      return;
    }
    if (parsed === this.npcCrewValue) {
      this.npcCrew.value = parsed === null ? '' : String(parsed);
      return;
    }
    await this.commitNpcCrew(parsed);
  }

  private async commitNpcCrew(next: number | null): Promise<void> {
    if (!this.deps.setNpcCrew) return;
    await this.deps.setNpcCrew(next);
    this.npcCrew.value = this.npcCrewValue === null ? '' : String(this.npcCrewValue);
    this.npcCrewAuto.setAttribute('aria-pressed', String(this.npcCrewValue === null));
    typedChanged();
  }

  /** What is wrong with the name as it is typed, or that there is none. */
  private sayName(): void {
    const typed = this.name.value;
    const why = typed === '' ? TEXT.shipPage.noName : this.troubleOf(typed);
    setText(this.nameTrouble, why ?? '');
    this.nameTrouble.hidden = why === null;
  }

  private troubleOf(name: string): string | null {
    const why = op('ship.nameTrouble', { name });
    return why === null ? null : TEXT.shipPage.nameTrouble(why);
  }

  private async setName(): Promise<void> {
    const typed = this.name.value;
    // Left as typed, with the reason under it: nothing of it is in the design until the game would take it.
    if (this.troubleOf(typed) !== null) return;
    this.typedName = false;
    if (this.page && typed.trim() !== this.page.name) await this.deps.run(TEXT.shipPage.label.name, { name: typed });
  }

  private choice(name: string, says: string, current: () => boolean, label: string, patch: { structure: number } | { streamlining: number }): Choice {
    const button = el('button', 'option ship-choice');
    button.type = 'button';
    const figures = el('span', 'detail'), trouble = el('span', 'detail warn');
    const words = el('span', 'module-words');
    words.append(el('span', 'module-name', name), el('span', 'detail', says), figures, trouble);
    button.append(words);
    const edit = patch as api.DesignPropertiesPatch;
    button.addEventListener('click', () => {
      if (!current()) void this.deps.run(label, edit);
    });
    button.addEventListener('pointerenter', () => {
      if (!current()) this.deps.preview(edit);
    });
    button.addEventListener('pointerleave', () => this.deps.preview(null));
    return { button, figures, trouble };
  }

  private mark(c: Choice, on: boolean): void {
    c.button.classList.toggle('current', on);
    c.button.setAttribute('aria-pressed', String(on));
  }

  private row(label: string, field: HTMLElement): HTMLElement {
    const row = el('label', 'ship-row');
    row.append(el('span', 'quality-name', label), field);
    return row;
  }

  private fill(select: HTMLSelectElement, values: Readonly<Record<string, number>>, words: Readonly<Record<number, string>>, set: (v: number, name: string) => void): void {
    for (const [name, v] of Object.entries(values)) {
      const o = el('option', '', words[v] ?? name);
      o.value = String(v);
      select.append(o);
    }
    select.addEventListener('change', () => set(Number(select.value), Object.entries(values).find(([, v]) => String(v) === select.value)?.[0] ?? select.value));
  }

  /** `value` null: the design's version of the file has no such field. */
  private pick(select: HTMLSelectElement, value: number | null, off: boolean): void {
    select.value = value === null ? '' : String(value);
    select.disabled = off || value === null;
  }
}

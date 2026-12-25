// SPDX-License-Identifier: MIT
// The door rows (door builder plan, Task 12), for a door or landing gear (texture plan Task 10): while one is selected,
// a slider over its stored states from Closed to Open (Extended to Retracted), the state's name, in the item panel a
// Stored row choosing the state the design holds (one undo step, made by the caller's `store`), a Play/Stop button, for
// a door in the item panel an Edit Motion… button running Door › Edit Motion… (Task 14; grayed with the same reason as
// the menu and F3), a line saying what the view shows outside the preview, and for a door the door marks' legend. They
// show in the item panel's Door or Landing Gear group and under the Make Door panel's rows (no Stored row there); every
// one follows the page's single DoorPreview, so two of them never disagree. The slider and Play make no step: the
// preview is drawn in the scene only.
//
// Prior art: Blender's timeline, a scrubber over the keyed frames with Play/Stop beside it; its keyframe insert, a
// stored change apart from scrubbing; the game's own Parts table state combo, the stored states only, by name.
import { TEXT } from '../../shared/text';
import { thumbOf, type DoorPreview } from '../view/door-preview';
import { finalizeNote, runStore, storedOptions } from './stored-state';

/** The item panel's extras: Edit Motion… (doors only) and the Stored row's step, each with whether it can run (true, or why not). */
export interface DoorRowExtras {
  edit?: { run(): void; available(): true | string };
  /** The same button on landing gear: Gear › Edit Motion…. */
  editGear?: { run(): void; available(): true | string };
  store?: { run(state: number): void | Promise<unknown>; available(): true | string };
}

export class DoorRows {
  readonly element: HTMLElement;
  private readonly slider: HTMLInputElement;
  private readonly sliderRow: HTMLElement;
  private readonly name: HTMLElement;
  private readonly empty: HTMLElement;
  private readonly none: HTMLElement;
  private readonly button: HTMLButtonElement;
  private readonly editButton: HTMLButtonElement | null;
  private readonly head: HTMLElement;
  private readonly storedRow: HTMLElement;
  private readonly storedSelect: HTMLSelectElement;
  private readonly finalNote: HTMLElement;
  private readonly storedLine: HTMLElement;
  private readonly legend: HTMLElement;
  private readonly edit: DoorRowExtras['edit'];
  private readonly editGear: DoorRowExtras['edit'];
  private readonly store: DoorRowExtras['store'];
  /** The options the Stored select holds now, as a key: rebuilt only when it changes, so a redraw keeps a dropdown open. */
  private optionsKey = '';
  private readonly off: () => void;

  /**
   * `play` runs door.play for a door (the registry's, so the menu, F3 and this button do one thing), Play directly for
   * landing gear; `extras.edit`, when given, door.editMotion and its availability, and `extras.store`, the Stored row's
   * step and its availability (true, or why not), each read each time the rows show the part. No `store`: no Stored row.
   */
  constructor(
    private readonly preview: DoorPreview,
    play: () => void,
    extras: DoorRowExtras = {},
  ) {
    const D = TEXT.door;
    this.edit = extras.edit;
    this.editGear = extras.editGear;
    this.store = extras.store;
    this.element = document.createElement('div');
    this.element.className = 'door-rows';
    this.element.dataset.role = 'door-rows';
    const head = (this.head = document.createElement('h3'));
    head.textContent = D.group;

    this.sliderRow = document.createElement('div');
    this.sliderRow.className = 'prop';
    const label = document.createElement('span');
    label.className = 'name';
    label.textContent = D.state;
    this.slider = document.createElement('input');
    this.slider.type = 'range';
    this.slider.min = '0';
    this.slider.step = '1';
    this.slider.dataset.door = 'state';
    this.slider.title = D.stateTip;
    this.slider.setAttribute('aria-label', D.state);
    this.slider.addEventListener('input', () => {
      const state = this.preview.stops[Number(this.slider.value)];
      if (state !== undefined) this.preview.setState(state);
    });
    this.name = document.createElement('span');
    this.name.className = 'state-name';
    this.name.dataset.door = 'state-name';
    this.sliderRow.append(label, this.slider, this.name);

    // The Stored row: what the design holds, apart from the slider's preview.
    this.storedRow = document.createElement('div');
    this.storedRow.className = 'prop';
    const storedLabel = document.createElement('span');
    storedLabel.className = 'name';
    storedLabel.textContent = D.stored;
    this.storedSelect = document.createElement('select');
    this.storedSelect.dataset.door = 'stored';
    this.storedSelect.setAttribute('aria-label', D.stored);
    this.storedSelect.addEventListener('change', () => {
      const state = Number(this.storedSelect.value);
      this.storedSelect.blur();
      if (!this.store || state === this.preview.storedState) return;
      this.preview.stop();
      // The step's change redraws the rows at the new stored state; a refused step leaves the old one, so redraw after.
      void runStore((s) => this.store!.run(s), state, () => this.show());
    });
    this.storedRow.append(storedLabel, this.storedSelect);
    this.finalNote = line('', 'finalize-note');

    this.empty = line(D.emptyState, 'empty-state');
    this.none = line(D.noStates, 'no-states');
    this.button = document.createElement('button');
    this.button.type = 'button';
    this.button.dataset.door = 'play';
    // The keys stay with the view: the button never takes the focus.
    this.button.addEventListener('mousedown', (e) => e.preventDefault());
    this.button.addEventListener('click', () => play());
    const buttons = document.createElement('div');
    buttons.className = 'prop';
    buttons.append(document.createElement('span'), this.button);
    this.editButton = this.edit ? document.createElement('button') : null;
    if (this.editButton) {
      const b = this.editButton;
      b.type = 'button';
      b.dataset.door = 'edit-motion';
      b.textContent = TEXT.menu.editMotion;
      b.addEventListener('mousedown', (e) => e.preventDefault());
      b.addEventListener('click', () => (this.preview.kind === 'gear' ? this.editGear : this.edit)?.run());
      buttons.append(b);
    }
    this.storedLine = line(D.storedLine, 'stored-line');
    // What the door marks in the view mean (view/door-marks.ts): they show while the rows do, for a door.
    this.legend = line(D.marksLegend, 'legend');
    // Without `store` (the Make Door and Edit Motion panels) there is no Stored row at all.
    this.element.append(head, this.sliderRow, ...(this.store ? [this.storedRow, this.finalNote] : []), this.empty, this.none, buttons, this.storedLine, this.legend);
    this.off = preview.onState(() => this.show());
    this.show();
  }

  dispose(): void {
    this.off();
    this.element.remove();
  }

  /** The rows as the preview is now: hidden with no door shown. */
  private show(): void {
    const p = this.preview;
    this.element.hidden = p.id === null;
    if (p.id === null) return;
    const kind = p.kind ?? 'door';
    const W = kind === 'gear' ? TEXT.gear : TEXT.door;
    this.head.textContent = W.group;
    this.slider.title = W.stateTip;
    this.empty.textContent = W.emptyState;
    this.none.textContent = W.noStates;
    this.storedLine.textContent = W.storedLine;
    this.legend.hidden = kind !== 'door';
    const stops = p.stops;
    const state = p.state;
    // A stuck or locked state isn't a stop: the thumb sits at the end it moves as, or the nearest stored stop.
    const at = thumbOf(stops, state, kind);
    this.sliderRow.hidden = stops.length === 0;
    this.none.hidden = stops.length > 0;
    this.slider.max = String(Math.max(0, stops.length - 1));
    if (this.slider.value !== String(at)) this.slider.value = String(at);
    this.name.textContent = state === null ? '' : W.stateName(state);
    this.empty.hidden = state === null || !p.isEmpty(state);
    this.button.disabled = stops.length === 0;
    this.button.textContent = p.playing ? TEXT.door.stop : TEXT.door.play;
    this.button.title = p.playing ? W.stopTip : W.playTip;
    this.button.setAttribute('aria-pressed', String(p.playing));
    if (this.editButton) {
      const run = kind === 'gear' ? this.editGear : this.edit;
      this.editButton.hidden = !run;
      const can = run ? run.available() : true;
      this.editButton.disabled = can !== true;
      this.editButton.title = can === true ? (kind === 'gear' ? TEXT.keymap['gear.editMotion'].what : TEXT.door.editMotionTip) : can;
    }
    this.showStored(W);
    this.element.dataset.playing = String(p.playing); // read by the smoke test
  }

  /** The Stored row and the Finalize note, as the part stores now; nothing without `store`. */
  private showStored(W: Words): void {
    const s = this.preview.storedStates;
    if (!this.store || !s) {
      this.finalNote.hidden = true;
      return;
    }
    const opts = storedOptions(s);
    const key = opts.map((o) => `${o.value}:${o.label}`).join('|');
    if (key !== this.optionsKey) {
      this.optionsKey = key;
      this.storedSelect.replaceChildren(...opts.map((o) => {
        const el = document.createElement('option');
        el.value = String(o.value);
        el.textContent = o.label;
        return el;
      }));
    }
    if (this.storedSelect.value !== String(s.current)) this.storedSelect.value = String(s.current);
    const can = this.store.available();
    this.storedSelect.disabled = can !== true;
    this.storedSelect.title = can === true ? W.storedTip : can;
    const note = finalizeNote(s);
    this.finalNote.hidden = note === null;
    this.finalNote.textContent = note ?? '';
  }
}

/** The words for a door or for landing gear. */
type Words = typeof TEXT.door | typeof TEXT.gear;

/** A note line under the rows, its role named for the smoke test. */
function line(text: string, role: string): HTMLElement {
  const p = document.createElement('p');
  p.className = 'msg note';
  p.dataset.role = role;
  p.textContent = text;
  return p;
}

// SPDX-License-Identifier: MIT
// The rows of the Finish panel (finish-panel.ts): a label and its control side by side under a group's heading, the color
// button with its swatch, and the text beside a field that says its value. The panel asks for rows by name and reads them
// back through `fields` and `rows`.
import { TEXT } from '../../shared/text';

export const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

export class FinishRows {
  readonly fields = new Map<string, HTMLInputElement | HTMLSelectElement>();
  readonly rows = new Map<string, HTMLElement>();
  private readonly shown = new Map<string, HTMLElement>();
  private readonly groups = new Map<string, HTMLElement>();
  private readonly swatches = new Map<string, HTMLElement>();

  /** `uid` starts each field's id; `body` takes the groups and the rows without one. */
  constructor(private readonly uid: string, private readonly body: HTMLElement) {}

  /**
   * A row named `name` in the group `group` (a heading over its rows; none for a row of its own at the end): its label
   * and its control, side by side. The label is tied to the row's first field, or, for a group of buttons, names the
   * group `labels`. `sub` indents the row under the one above.
   */
  add(group: string | null, name: string, label: string, content: HTMLElement[], fields: Record<string, HTMLInputElement | HTMLSelectElement>, sub = false, labels?: HTMLElement): HTMLElement {
    const row = el('div', sub ? 'fin-row sub' : 'fin-row');
    row.dataset.row = name;
    const text = el('label', 'fin-label', label);
    const cell = el('div', 'fin-control');
    cell.append(...content);
    row.append(text, cell);
    const field = Object.values(fields)[0];
    if (field) {
      field.id = `${this.uid}-${name}`;
      text.htmlFor = field.id;
    } else if (labels) {
      text.id = `${this.uid}-${name}-label`;
      labels.setAttribute('aria-labelledby', text.id);
    }
    for (const [k, f] of Object.entries(fields)) this.fields.set(k, f);
    this.rows.set(name, row);
    let host: HTMLElement = this.body;
    if (group !== null) {
      let box = this.groups.get(group);
      if (!box) {
        box = el('section', 'fin-group');
        box.dataset.group = group;
        box.append(el('h4', 'fin-heading', TEXT.surface.finish.headings[group as keyof typeof TEXT.surface.finish.headings]));
        this.groups.set(group, box);
        this.body.append(box);
      }
      host = box;
    }
    host.append(row);
    return row;
  }

  /**
   * A color input as a button: a swatch and the color's text (or "mixed", or none), the input itself covering the button
   * so a click opens the picker. The text is field `name`'s value (data-value).
   */
  colorButton(name: string, input: HTMLInputElement): HTMLElement {
    const box = el('span', 'fin-color');
    const swatch = el('span', 'swatch');
    const word = this.valueEl(name);
    this.swatches.set(name, swatch);
    box.append(swatch, word, input);
    input.addEventListener('input', () => this.colorShown(name, input.value));
    return box;
  }

  /** Shows color `name` as `hex`, or as mixed or none. */
  colorShown(name: string, state: string | 'mixed' | null): void {
    const swatch = this.swatches.get(name);
    const isColor = state !== null && state !== 'mixed' && state !== '';
    if (swatch) {
      swatch.classList.toggle('mixed', state === 'mixed');
      swatch.classList.toggle('none', !isColor && state !== 'mixed');
      swatch.style.background = isColor ? state : '';
    }
    this.show(name, state === 'mixed' ? TEXT.surface.mixed : isColor ? state.toUpperCase() : TEXT.surface.finish.noColor);
  }

  /** A span showing field `name`'s value (data-value). */
  valueEl(name: string): HTMLElement {
    const s = el('span', 'fin-value');
    s.dataset.value = name;
    this.shown.set(name, s);
    return s;
  }

  show(name: string, text: string): void {
    const s = this.shown.get(name);
    if (s) s.textContent = text;
  }
}

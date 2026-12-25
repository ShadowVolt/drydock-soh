// SPDX-License-Identifier: MIT
// A small stand-in for the page's DOM, enough for panels built with createElement, append and event listeners (the
// Surface tab's tests): elements keep their children, classes, data, style and listeners, and a few selectors work
// (a tag, .class, #id, [data-name] and [data-name="value"]). Installed on globalThis for one test at a time.

type Listener = (e: Record<string, unknown>) => void;

export class FakeEl {
  children: FakeEl[] = [];
  /** A canvas that can't be drawn on, as a page without one answers. */
  getContext(): null {
    return null;
  }
  parent: FakeEl | null = null;
  dataset: Record<string, string> = {};
  /** setProperty is there and not listed, as on a page. */
  style: Record<string, string> = Object.defineProperty({}, 'setProperty', {
    value(this: Record<string, string>, k: string, v: string) {
      this[k] = v;
    },
  });
  attrs: Record<string, string> = {};
  id = '';
  textContent = '';
  title = '';
  /** The text of a field, with the caret as a page keeps it: setting a different value puts the caret at the end. */
  private typed = '';
  selectionStart = 0;
  selectionEnd = 0;
  type = '';
  scrollTop = 0;
  tabIndex = -1;
  placeholder = '';
  hidden = false;
  checked = false;
  disabled = false;
  /** A details element's state; a test sets it and fires 'toggle'. */
  open = false;
  draggable = false;
  src = '';
  alt = '';
  private cls = new Set<string>();
  private readonly listeners = new Map<string, Listener[]>();
  /** A template's content: its first child is what innerHTML made. */
  content: { firstElementChild: FakeEl | null } = { firstElementChild: null };

  constructor(readonly tagName: string) {}

  get value(): string {
    return this.typed;
  }
  set value(v: string) {
    if (v === this.typed) return;
    this.typed = v;
    this.selectionStart = this.selectionEnd = v.length;
  }
  setSelectionRange(a: number, b: number): void {
    this.selectionStart = a;
    this.selectionEnd = b;
  }
  private captured = new Set<number>();
  setPointerCapture(id: number): void {
    this.captured.add(id);
  }
  hasPointerCapture(id: number): boolean {
    return this.captured.has(id);
  }
  releasePointerCapture(id: number): void {
    this.captured.delete(id);
  }
  /** As a page does when an element leaves the document: it and what is under it lose the keys and any pointer capture. */
  private leave(): void {
    const d = (globalThis as { document?: { activeElement: unknown } }).document;
    for (const e of [this, ...this.all()]) {
      if (d?.activeElement === e) d.activeElement = null;
      e.captured.clear();
    }
  }
  get className(): string {
    return [...this.cls].join(' ');
  }
  set className(v: string) {
    this.cls = new Set(v.split(/\s+/).filter(Boolean));
  }
  readonly classList = {
    add: (...c: string[]) => c.forEach((x) => this.cls.add(x)),
    remove: (...c: string[]) => c.forEach((x) => this.cls.delete(x)),
    contains: (c: string) => this.cls.has(c),
    toggle: (c: string, on?: boolean) => {
      const want = on ?? !this.cls.has(c);
      if (want) this.cls.add(c);
      else this.cls.delete(c);
      return want;
    },
  };
  set innerHTML(_v: string) {
    this.content = { firstElementChild: new FakeEl('svg') };
  }
  get isConnected(): boolean {
    return true;
  }
  append(...c: (FakeEl | string)[]): void {
    for (const x of c) {
      const e = typeof x === 'string' ? Object.assign(new FakeEl('#text'), { textContent: x }) : x;
      e.parent?.removeChild(e);
      e.parent = this;
      this.children.push(e);
    }
  }
  appendChild(x: FakeEl): FakeEl {
    this.append(x);
    return x;
  }
  prepend(...c: FakeEl[]): void {
    const rest = this.children;
    this.children = [];
    this.append(...c);
    this.children.push(...rest);
  }
  replaceChildren(...c: FakeEl[]): void {
    for (const x of this.children) {
      x.leave();
      x.parent = null;
    }
    this.children = [];
    this.append(...c);
  }
  replaceWith(x: FakeEl): void {
    const p = this.parent;
    if (!p) return;
    const i = p.children.indexOf(this);
    x.parent?.removeChild(x);
    p.children[i] = x;
    x.parent = p;
    this.parent = null;
  }
  insertBefore(x: FakeEl, ref: FakeEl | null): void {
    x.parent?.removeChild(x);
    const i = ref ? this.children.indexOf(ref) : -1;
    x.parent = this;
    if (i < 0) this.children.push(x);
    else this.children.splice(i, 0, x);
  }
  closest(sel: string): FakeEl | null {
    return this.matches(sel) ? this : (this.parent?.closest(sel) ?? null);
  }
  get parentElement(): FakeEl | null {
    return this.parent;
  }
  get lastElementChild(): FakeEl | null {
    return this.children.at(-1) ?? null;
  }
  get nextElementSibling(): FakeEl | null {
    return this.parent?.children[this.parent.children.indexOf(this) + 1] ?? null;
  }
  get previousElementSibling(): FakeEl | null {
    return this.parent?.children[this.parent.children.indexOf(this) - 1] ?? null;
  }
  contains(x: FakeEl | null): boolean {
    return x === this || (x?.parent ? this.contains(x.parent) : false);
  }
  removeChild(x: FakeEl): void {
    if (this.children.includes(x)) x.leave();
    this.children = this.children.filter((c) => c !== x);
    x.parent = null;
  }
  remove(): void {
    this.parent?.removeChild(this);
  }
  setAttribute(k: string, v: string): void {
    this.attrs[k] = v;
  }
  getAttribute(k: string): string | null {
    return this.attrs[k] ?? null;
  }
  hasAttribute(k: string): boolean {
    return k in this.attrs;
  }
  removeAttribute(k: string): void {
    delete this.attrs[k];
  }
  toggleAttribute(k: string, on = !(k in this.attrs)): boolean {
    if (on) this.attrs[k] = '';
    else delete this.attrs[k];
    return on;
  }
  /** A select's choices. */
  get options(): FakeEl[] {
    return this.children;
  }
  addEventListener(type: string, fn: Listener): void {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), fn]);
  }
  removeEventListener(type: string, fn: Listener): void {
    this.listeners.set(type, (this.listeners.get(type) ?? []).filter((f) => f !== fn));
  }
  /** Calls the listeners for `type` with an event holding `extra`. */
  fire(type: string, extra: Record<string, unknown> = {}): void {
    const e = { type, target: this, preventDefault: () => undefined, stopPropagation: () => undefined, clientX: 0, clientY: 0, ...extra };
    for (const fn of this.listeners.get(type) ?? []) fn(e);
  }
  click(): void {
    this.fire('click');
  }
  /** Nothing scrolls here. */
  scrollIntoView(): void {}
  /** As a page keeps it: the element with the keys is document.activeElement until it is blurred. */
  focus(): void {
    const d = (globalThis as { document?: { activeElement: unknown } }).document;
    if (!d) return;
    // As a page does it: the element that had the keys is blurred first, while nothing has them.
    const was = d.activeElement as FakeEl | null;
    d.activeElement = null;
    if (was && was !== this) was.fire('blur');
    d.activeElement = this;
  }
  blur(): void {
    const d = (globalThis as { document?: { activeElement: unknown } }).document;
    if (d?.activeElement === this) d.activeElement = null;
  }
  select(): void {}
  getBoundingClientRect(): { left: number; top: number; right: number; bottom: number; width: number; height: number } {
    return { left: 0, top: 0, right: 100, bottom: 100, width: 100, height: 100 };
  }
  /** Every element under this one, depth first. */
  all(): FakeEl[] {
    return this.children.flatMap((c) => [c, ...c.all()]);
  }
  /** Text of this element and everything under it. */
  text(): string {
    return [this.textContent, ...this.children.map((c) => c.text())].join('');
  }
  private matches(sel: string): boolean {
    return sel.split(',').some((one) => {
      const parts = one.trim().match(/[.#]?[\w-]+|\[[^\]]+\]/g) ?? [];
      return parts.every((p) => {
        if (p.startsWith('.')) return this.cls.has(p.slice(1));
        if (p.startsWith('#')) return this.id === p.slice(1);
        if (p.startsWith('[')) {
          const m = p.match(/^\[data-([\w-]+)(?:="?([^"\]]*)"?)?\]$/);
          if (!m) return false;
          const key = m[1]!.replace(/-([a-z])/g, (_, c: string) => c.toUpperCase());
          return m[2] === undefined ? key in this.dataset : this.dataset[key] === m[2];
        }
        return this.tagName === p;
      });
    });
  }
  querySelectorAll(sel: string): FakeEl[] {
    return this.all().filter((e) => e.matches(sel));
  }
  querySelector(sel: string): FakeEl | null {
    return this.querySelectorAll(sel)[0] ?? null;
  }
}

/** Puts a fake document (and Option, the dialog-free globals panels use) on globalThis; the answer puts back what was there. `minimize(on)` hides or shows the window as the system does, firing visibilitychange. */
export function installFakeDom(): { body: FakeEl; restore: () => void; minimize: (on: boolean) => void } {
  const g = globalThis as Record<string, unknown>;
  const keys = ['document', 'Option', 'HTMLInputElement', 'window'];
  const saved = Object.fromEntries(keys.map((k) => [k, g[k]]));
  const body = new FakeEl('body');
  // Its own listeners, so a test can minimize the window (visibilityState 'hidden') and fire visibilitychange.
  const heard = new Map<string, Set<(e: unknown) => void>>();
  g.document = {
    createElement: (t: string) => new FakeEl(t), createElementNS: (_space: string, t: string) => new FakeEl(t), createTextNode: (t: string) => Object.assign(new FakeEl('#text'), { textContent: t }), body, activeElement: null, visibilityState: 'visible',
    addEventListener: (type: string, fn: (e: unknown) => void) => void (heard.get(type) ?? heard.set(type, new Set()).get(type)!).add(fn),
    removeEventListener: (type: string, fn: (e: unknown) => void) => void heard.get(type)?.delete(fn),
    dispatchEvent: (e: { type: string }) => ([...(heard.get(e.type) ?? [])].forEach((fn) => fn(e)), true),
  };
  g.Option = class extends FakeEl {
    constructor(text: string, value: string) {
      super('option');
      this.textContent = text;
      this.value = value;
    }
  };
  g.HTMLInputElement = FakeEl;
  g.window = { drydock: {} };
  return {
    body,
    minimize: (on) => {
      const doc = g.document as { visibilityState: string; dispatchEvent(e: { type: string }): boolean };
      doc.visibilityState = on ? 'hidden' : 'visible';
      doc.dispatchEvent({ type: 'visibilitychange' });
    },
    restore: () => {
      for (const k of keys) g[k] = saved[k];
    },
  };
}

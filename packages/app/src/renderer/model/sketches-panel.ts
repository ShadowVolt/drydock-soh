// SPDX-License-Identifier: MIT
// The right panel's Sketches group, as Blender's annotation layers list: one row a sketch, with its eye (shown or
// hidden), where it is drawn and how many strokes it has, its lock, Erase all and Remove. Each button is one companion
// edit (setSketch or removeSketch), one undo step; core's refusal (Erase all on a locked sketch) goes to the status bar.
// It reads the companion, so Claude's set_sketch, an undo and the Annotate tool's strokes show at once.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { icon, type IconName } from '../icons';
import type { WorkspaceContext } from '../workspaces';

function button(iconName: IconName, tip: string, action: string, click: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.title = tip;
  b.dataset.action = action;
  b.append(icon(iconName));
  b.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
  b.addEventListener('click', click);
  return b;
}

/** Where sketch `s` is drawn, in words: over a picture by its file's name, in the view, or on a picture that is gone. */
export function sketchWhere(s: api.Sketch, references: readonly api.ReferencePlane[]): string {
  if (s.on === 'world') return TEXT.sketch.inView;
  const ref = s.on.reference;
  const p = references.find((r) => r.id === ref);
  return p ? TEXT.sketch.onPicture(p.file.split('/').pop() ?? p.file) : TEXT.sketch.pictureGone(ref);
}

/**
 * Sketch `s`'s row as the panel words it: its id, where it is drawn and its strokes, then, when it is left shown on a
 * picture that is there but hidden, that it is hidden with its picture (api.sketchShown); and its eye's tooltip.
 */
export function sketchRowWords(s: api.Sketch, references: readonly api.ReferencePlane[]): { text: string; eyeTip: string } {
  const t = TEXT.sketch;
  const row = t.row(s.id, sketchWhere(s, references), s.strokes.length);
  const withPicture = !s.hidden && s.on !== 'world' && references.some((r) => r.id === (s.on as { reference: string }).reference) && !api.sketchShown(s, references);
  return withPicture ? { text: `${row}, ${t.withPicture}`, eyeTip: t.withPictureTip } : { text: row, eyeTip: t.showTip };
}

export class SketchesPanel {
  readonly element: HTMLElement;
  private readonly offs: (() => void)[] = [];
  private unsubHost: () => void;
  private host: WorkspaceContext['session']['host'];

  /** `some`: told whether there are any, for the group to be there only then. */
  constructor(private readonly ctx: WorkspaceContext, private readonly some: (are: boolean) => void) {
    this.element = document.createElement('div');
    this.element.id = 'sketches';
    this.host = ctx.session.host;
    this.unsubHost = this.host.onChange(() => this.render());
    this.offs.push(
      ctx.session.onState(() => {
        if (ctx.session.host !== this.host) {
          this.unsubHost();
          this.host = ctx.session.host;
          this.unsubHost = this.host.onChange(() => this.render());
        }
        this.render();
      }),
    );
    this.render();
  }

  dispose(): void {
    for (const off of this.offs) off();
    this.unsubHost();
    this.element.remove();
  }

  /** One companion edit; core's refusal goes to the status bar. */
  private send(e: api.CompanionEdit): void {
    this.ctx.session.host.companionEdit(e).catch((err: unknown) =>
      this.ctx.status(err instanceof Error ? err.message.replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '') : String(err), 'problem'));
  }

  private render(): void {
    const c = this.ctx.session.host.companion;
    this.element.replaceChildren(...c.sketches.map((s) => this.row(s, c.references)));
    this.some(c.sketches.length > 0);
    // Read by the smoke test: the sketches listed.
    this.element.dataset.count = String(c.sketches.length);
  }

  private row(s: api.Sketch, references: readonly api.ReferencePlane[]): HTMLElement {
    const t = TEXT.sketch;
    const box = document.createElement('div');
    box.className = 'ref-head';
    box.dataset.sketch = s.id;
    const words = sketchRowWords(s, references);
    const eye = button(s.hidden ? 'eye-off' : 'eye', words.eyeTip, 'shown', () => this.send(api.setSketch({ ...s, hidden: !s.hidden })));
    eye.setAttribute('aria-pressed', String(!s.hidden));
    const name = document.createElement('span');
    name.className = 'ref-name';
    name.textContent = words.text;
    name.title = name.textContent;
    const lock = button(s.locked ? 'lock' : 'lock-open', s.locked ? t.unlockTip : t.lockTip, 'locked', () => this.send(api.setSketch({ ...s, locked: !s.locked })));
    lock.setAttribute('aria-pressed', String(s.locked));
    const erase = button('eraser', s.locked ? t.lockedTip : t.eraseAllTip, 'erase-all', () => this.send(api.setSketch({ ...s, strokes: [] })));
    erase.disabled = s.locked || s.strokes.length === 0;
    const remove = button('trash', t.removeTip, 'remove', () => this.send(api.removeSketch(s.id)));
    box.append(eye, name, lock, erase, remove);
    return box;
  }
}

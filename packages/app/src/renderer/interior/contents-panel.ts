// SPDX-License-Identifier: MIT
// What the Interior tab has for the picked things, so that nothing sends the user to another tab: the room's note, Put on
// floor and its two sisters, the ways of arranging, and in a panel of their own the Surface tab's Finish rows for
// the picked faces, with the way to its UVs and paint. The UV editor and painting stay in Surface; a button takes the same pick there.
import * as api from '@drydock-soh/core/api';
import type { InteriorAction } from '../../shared/interior-menu';
import type { ListedActionId } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { FinishPanel } from '../surface/finish-panel';
import { pickedFaces } from '../surface/picked-faces';
import { refreshOnce } from '../surface/refresh-hold';
import { el, setText } from '../systems/dom';
import { rowOf } from '../view/part-rows';
import { keepsTurn } from './arrange-tool';
import { pickedThings, roomOfThing } from './contents';
import type { InteriorDeps, InteriorPanel } from './deps';
import { button, Check, gray } from './fields';
import type { InteriorChange } from './state';

const PLACE: readonly InteriorAction[] = ['interior.putOnFloor', 'interior.putOnWall', 'interior.hang'];
const ARRANGE: readonly InteriorAction[] = ['interior.row', 'interior.ring', 'interior.mirror', 'interior.align', 'interior.space'];

export class ContentsPanel implements InteriorPanel {
  readonly element = el('div', 'contents-panel');
  private readonly note = el('p', 'note');
  private readonly buttons: (readonly [ListedActionId, HTMLButtonElement])[] = [];
  private readonly keepTurn: Check;
  private readonly offSelection: () => void;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.contents;
    const row = (actions: readonly ListedActionId[]): HTMLElement => {
      const seg = el('div', 'buttons');
      for (const a of actions) {
        const b = button(a in t.buttons ? t.buttons[a as keyof typeof t.buttons] : TEXT.actions[a], () => void d.ctx.actions.run(a, d.ctx.view.mode));
        this.buttons.push([a, b]);
        seg.append(b);
      }
      return seg;
    };
    this.keepTurn = new Check(t.keepTurn, () => void d.ctx.actions.run('interior.keepTurn', d.ctx.view.mode), t.keepTurnTip);
    this.element.append(this.note, row(PLACE), this.keepTurn.element, row(ARRANGE));
    this.offSelection = d.ctx.selection.onChange(() => this.draw());
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('view') || what.has('design') || what.has('tool') || what.has('turn')) this.draw();
  }
  dispose(): void {
    this.offSelection();
    this.element.remove();
  }

  private draw(): void {
    const { d } = this;
    const things = pickedThings(d);
    const { design } = d.host();
    const allWindows = things.length > 0 && things.every((id) => rowOf(design, id)?.type === api.PART_TYPES.Window);
    this.element.hidden = things.length === 0 || allWindows;
    if (this.element.hidden) return;
    const room = roomOfThing(d, things[0]!);
    const note = room?.key ? (d.host().companion.rooms?.rooms[room.key]?.note?.text ?? '') : '';
    setText(this.note, note ? TEXT.interior.contents.note(room!.name, note) : '');
    this.note.hidden = note === '';
    this.keepTurn.show(keepsTurn());
    for (const [a, b] of this.buttons) {
      const can = d.ctx.actions.available(a, d.ctx.view.mode);
      gray(b, can === true ? null : typeof can === 'string' ? can : '', TEXT.keymap[a].what);
    }

  }
}

/** The Surface tab's Finish rows, on the picked things' faces: every face in object mode, the picked ones in edit mode. */
export class FinishRows implements InteriorPanel {
  readonly element = el('div', 'contents-finish');
  private readonly finish: FinishPanel;
  private readonly offs: (() => void)[];
  private shown = '';

  constructor(private readonly d: InteriorDeps) {
    const { ctx } = d;
    this.finish = new FinishPanel(ctx, this.element, {
      onUnits: (fn) => ctx.view.onUnits(fn),
      setPreview: (s: api.EffectState) => ctx.effects?.setState(s),
      effectState: () => ctx.effects?.state() ?? 'live',
    });
    const surface = button(TEXT.interior.contents.buttons['interior.finishInSurface'], () => void ctx.actions.run('interior.finishInSurface', ctx.view.mode));
    surface.title = TEXT.keymap['interior.finishInSurface'].what;
    this.element.append(surface);
    this.offs = [ctx.selection.onChange(() => this.again()), ctx.view.edit.onChange(() => this.again())];
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) this.shown = '';
    if (what.has('rooms') || what.has('view') || what.has('design')) this.again();
  }
  dispose(): void {
    for (const off of this.offs) off();
    this.finish.dispose();
    this.element.remove();
  }

  private again(): void {
    refreshOnce(this, () => this.draw());
  }
  private draw(): void {
    const things = pickedThings(this.d);
    this.element.hidden = things.length === 0;
    if (!things.length) return;
    const faces = pickedFaces(this.d.ctx);
    // A new list of rooms comes after each step and says nothing of the faces: they are read again only when they, or the design, differ.
    const key = JSON.stringify(faces);
    if (key === this.shown) return;
    this.shown = key;
    this.finish.show(faces);
  }
}

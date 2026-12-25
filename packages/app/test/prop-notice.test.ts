// SPDX-License-Identifier: MIT
// The prop panel where there is no list to place from: its line and the one button that leads on.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { ToolSlot } from '../src/renderer/frame/tool-slot';
import { openBlocked, openMakeHere } from '../src/renderer/model/model-workspace';
import { TEXT } from '../src/shared/text';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';

describe('the prop panel with nothing to place', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => void (dom = installFakeDom()));
  afterEach(() => dom.restore());

  function page() {
    const actions = new ActionRegistry({ status: () => undefined, busy: () => false });
    const picks = new Set<() => void>();
    const slot = new ToolSlot();
    const off = () => () => undefined;
    const ctx = { actions, slot, session: { host: { onChange: off }, onState: off }, selection: { onChange: (fn: () => void) => (picks.add(fn), () => void picks.delete(fn)) }, view: { mode: 'object', edit: { on: false, onChange: off } } };
    const panel = (): FakeEl => slot.now!.tool.element as unknown as FakeEl;
    return { ctx: ctx as never, actions, slot, pick: () => picks.forEach((fn) => fn()), button: () => panel().querySelector('.primary') as FakeEl & { disabled: boolean; title: string }, line: () => panel().querySelector('.note')!.textContent };
  }

  it('says what stands in the way, and its button runs the mend', () => {
    const p = page();
    const ran: string[] = [];
    p.actions.register('library.open', { run: () => void ran.push('open') });
    openBlocked(p.ctx, { why: TEXT.props.noPlaceable, mend: 'open' });
    expect([p.line(), p.button().textContent]).toEqual([TEXT.props.noPlaceable, TEXT.props.openButton]);
    p.button().fire('click');
    expect(ran).toEqual(['open']);
  });

  it("in the library's own tab offers Make Prop from Selection, grayed with its reason while nothing is picked", () => {
    const p = page();
    let can: true | string = TEXT.menu.needsParts;
    p.actions.register('prop.make', { available: () => can, run: () => undefined }, 'object');
    openMakeHere(p.ctx);
    expect([p.button().textContent, p.button().disabled, p.button().title]).toEqual([TEXT.actions['prop.make'], true, TEXT.menu.needsParts]);
    can = true;
    p.pick();
    expect([p.button().disabled, p.button().title]).toEqual([false, '']);
  });
});

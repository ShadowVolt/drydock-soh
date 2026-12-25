// SPDX-License-Identifier: MIT
// The knife's clicks as a state machine, on a flat view a pixel a foot with no core: what each click, double click, Ctrl+Z and
// stop makes of the row `cut`.
import { describe, expect, it } from 'vitest';
import type { KnifeShown } from '@drydock-soh/core-rs';
import { cutOf, knifePointer, type KnifeClick, type KnifeHost } from '../src/renderer/model/knife-tool';
import type { ToolView } from '../src/renderer/model/hull-tools';

const none = { shift: false, ctrl: false };
const down = { along: [0, 0, -1] as [number, number, number] };
const side = { along: [0, -1, 0] as [number, number, number] };

/** An answer with nothing drawn, refused at `stop`. */
const answer = (stop: boolean): KnifeShown => ({ places: new Float64Array(), starts: new Uint32Array(), on: new Uint8Array(), cuts: new Uint8Array(), stop: stop ? { line: 0, after: 0, at: [0, 0, 0], why: 'gap' } : null });

/** A knife over the plane z = 0; a segment reaching x >= 100 is refused. */
function knife() {
  const values = new Map<string, unknown>();
  const said: string[] = [];
  let closed = false;
  const host: KnifeHost = {
    part: () => 1,
    hit: (px) => ({ kind: 'face', at: [px[0], px[1], 0], px, part: 1, on: { face: 0 } }),
    project: (at) => [at[0], at[1]],
    face: () => null,
    number: { show: () => undefined, hide: () => undefined, clear: () => undefined, typed: () => undefined, entered: () => undefined, typing: false, at: () => null },
    units: () => 'ft',
    from: () => down,
    ask: (cut) => answer(cut.lines.some((l) => l.points.some((p) => p[0] >= 100))),
    onStep: () => () => undefined,
    frame: () => () => undefined,
    mark: () => undefined,
    keymap: () => [],
    lines: { show: () => undefined },
    redraw: () => undefined,
    dispose: () => undefined,
  };
  const v = {
    knife: () => host,
    values: () => values,
    set: (k: string, x: unknown) => void (x === undefined ? values.delete(k) : values.set(k, x)),
    status: (t: string) => void said.push(t),
    apply: () => undefined,
    close: () => void (closed = true),
  } as unknown as ToolView;
  const want = knifePointer(v);
  const points = () => (values.get('cut') as ReturnType<typeof cutOf>)?.lines[0]?.points;
  return { want, points, said, closed: () => closed };
}

describe('the knife', () => {
  it('begins another line where the view changed, from the last point', () => {
    const clicks: KnifeClick[] = [{ at: [0, 0, 0], from: down }, { at: [1, 0, 0], from: down }, { at: [1, 1, 0], from: side }];
    expect(cutOf(clicks)?.lines).toEqual([{ points: [[0, 0, 0], [1, 0, 0]], ...down }, { points: [[1, 0, 0], [1, 1, 0]], ...side }]);
    expect(cutOf(clicks.slice(0, 1))).toBeNull();
  });

  it('adds a point a click, closes on a double click and takes clicks back', () => {
    const k = knife();
    k.want.click!([0, 0], none);
    expect(k.points()).toBeUndefined();
    k.want.click!([10, 0], none);
    k.want.click!([10, 10], none);
    // The same place again, as the second click of a double click comes first.
    k.want.click!([10, 10], none);
    expect(k.points()).toHaveLength(3);
    k.want.double!([10, 10], none);
    expect(k.points()).toEqual([[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 0, 0]]);
    k.want.undo!.run();
    expect(k.points()).toHaveLength(3);
    k.want.undo!.run();
    k.want.undo!.run();
    expect(k.points()).toBeUndefined();
    expect(k.want.undo!.takes()).toBe(true);
    k.want.undo!.run();
    expect(k.want.undo!.takes()).toBe(false);
  });

  it('keeps out a point the line cannot reach, and a right click closes', () => {
    const k = knife();
    k.want.click!([0, 0], none);
    k.want.click!([10, 0], none);
    k.want.click!([100, 0], none);
    expect(k.points()).toHaveLength(2);
    expect(k.said.at(-1)).toContain('gap');
    k.want.menu!([0, 0]);
    expect(k.closed()).toBe(true);
  });
});

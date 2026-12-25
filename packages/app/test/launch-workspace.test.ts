// SPDX-License-Identifier: MIT
// The Launch tab: which half of a tab a cause leads to, and the Game library, open while it stands here.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { halfOf } from '../src/renderer/checks/problems-panel';
import { launchWorkspace, setLaunchParts } from '../src/renderer/launch/launch-workspace';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

vi.mock('../src/renderer/model/model-workspace', () => ({ viewFrame: () => new FakeEl('div') }));
vi.mock('../src/renderer/checks/problems', () => ({
  onPageStart: () => undefined,
  pageProblems: () => ({ checks: { failed: null, updating: false }, list: null, details: false, opened: null, onChange: () => () => undefined }),
}));

describe('the Launch tab', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('a cause leads to the half of its tab that has what mends it', () => {
    const of = (id: string, area: 'shape' | 'rooms' | 'look' | 'systems', topic: string): string | undefined => halfOf({ id, area, topic: topic as never })?.job;
    expect(of('hull-unstreamlined', 'systems', 'hull')).toBe('ship');
    expect(of('no-fuel', 'systems', 'systems')).toBe('volumes');
    expect(of('hold-no-access', 'rooms', 'systems')).toBe('furnish');
    expect(of('no-captain-berth', 'rooms', 'crew')).toBe('furnish');
    expect(of('station-unreachable', 'rooms', 'crew')).toBe('crew');
    expect(of('rooms-gap', 'rooms', 'rooms')).toBe('layout');
    expect(of('no-hull', 'shape', 'hull')).toBeUndefined();
  });

  it('the Game library stands open here, and with the files as it was; closed here, it stays closed', () => {
    const home = new FakeEl('section');
    const library = new FakeEl('details');
    home.append(library);
    setLaunchParts({ finalize: new FakeEl('section') as never, library: library as never });
    const main = new FakeEl('main');
    const show = (): void => launchWorkspace.mount(main as never, {} as never);
    show();
    expect(library.open).toBe(true);
    launchWorkspace.unmount();
    expect([library.parent === home, library.open]).toEqual([true, false]);
    show();
    library.open = false;
    launchWorkspace.unmount();
    show();
    expect(library.open).toBe(false);
    launchWorkspace.unmount();
  });
});

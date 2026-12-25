// SPDX-License-Identifier: MIT
// What the Interior tab's drags and changes must never do (renderer/interior/drag.ts, room-edits.ts): make a step nobody
// asked for. The smoke case drags, lets go and calls one off; these are the ways a drag ends that it doesn't go.
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import type { PreviewAnswer } from '../src/shared/doc-protocol';
import type { InteriorDeps } from '../src/renderer/interior/deps';
import { EditDrag, PreviewBoard } from '../src/renderer/interior/drag';
import { madeBy } from '../src/renderer/interior/delete-rooms';
import { commitRooms, inTurn } from '../src/renderer/interior/room-edits';
import { DEFAULT_SETTINGS } from '../src/shared/ipc';

const settings = vi.hoisted(() => ({ resizeWalked: 'leave' }));
vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => settings, settingsSoFar: () => settings, hallwayEnds: () => ({}) }));

const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
const answer = (): PreviewAnswer => ({ ok: true }) as unknown as PreviewAnswer;

/** A tab with a design that counts what is asked of it and the steps made in it. */
function tab() {
  const asked: ((a: PreviewAnswer) => void)[] = [];
  const stepped = new Set<() => void>();
  const said: unknown[][] = [];
  const edit = vi.fn(async () => ({}));
  const host = {
    mark: 0,
    edit,
    companion: api.EMPTY_COMPANION,
    preview: vi.fn((_: unknown) => new Promise<PreviewAnswer>((r) => void asked.push(r))),
    onChange: (fn: () => void) => (stepped.add(fn), () => void stepped.delete(fn)),
    tell: () => {},
  };
  const previews = new PreviewBoard();
  const d = {
    host: () => host,
    previews,
    state: { row: () => ({ parts: [81] }) },
    ctx: {
      session: { onState: () => () => {} },
      status: (...a: unknown[]) => void said.push(a),
      units: () => 'ft',
      view: { toolPreview: { show: () => {} }, viewport: { invalidate: () => {} } },
    },
  } as unknown as InteriorDeps;
  /** A drag along x, back where it began at 0. */
  const drag = () => new EditDrag<number>(d, { rooms: ['a'], label: () => 'Move room', edits: (x) => (x === 0 ? null : [api.moveRooms(['a'], [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])]) });
  return { d, edit, previews, asked, said, drag, step: () => [...stepped].forEach((fn) => fn()) };
}

describe('a drag in the Interior tab', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('asks for one preview at a time, and draws none that comes after it ended', async () => {
    const t = tab();
    const drag = t.drag();
    drag.to(1);
    drag.to(2);
    drag.to(3);
    expect(t.asked).toHaveLength(1);
    t.asked[0]!(answer());
    await settle();
    expect(t.asked).toHaveLength(2); // the newest place alone
    expect(t.previews.now).not.toBeNull();
    drag.cancel();
    t.asked[1]!(answer());
    await settle();
    expect(t.previews.now).toBeNull();
  });

  it('dragged out and back makes no step', async () => {
    const t = tab();
    const drag = t.drag();
    drag.to(5);
    drag.to(0);
    t.asked[0]!(answer());
    await settle();
    expect(t.previews.now).toBeNull();
    expect(await drag.release()).toBe(false);
    expect(t.edit).not.toHaveBeenCalled();
  });

  it("ends at a step by Claude or an undo, and its release then makes none over that step", async () => {
    const t = tab();
    const drag = t.drag();
    drag.to(5);
    t.step();
    expect(drag.live).toBe(false);
    expect(t.said.at(-1)).toEqual([TEXT.interior.dragEnded, 'warning']);
    expect(await drag.release()).toBe(false);
  });

  it('what is pressed again before the step is back waits for it, and reads the design then', async () => {
    const t = tab();
    let back!: () => void;
    let made = 0;
    const seen: number[] = [];
    const first = inTurn(t.d, () => new Promise<boolean>((r) => (back = () => (made++, r(true)))));
    const second = inTurn(t.d, async () => (seen.push(made), true));
    await settle();
    expect(seen).toEqual([]);
    back();
    expect([await first, await second]).toEqual([true, true]);
    expect(seen).toEqual([1]);
  });

  it('Cancel on Keep track of a found room changes nothing', async () => {
    const ask = vi.fn(async () => 1);
    vi.stubGlobal('window', { drydock: { ask } });
    const t = tab();
    expect(await commitRooms(t.d, 'Move room', ['read:81'], [])).toBe(false);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(t.edit).not.toHaveBeenCalled();
  });

  it('a room just taken over, still picked by the name it was found by, is deleted as one Drydock keeps track of', () => {
    const user = { parts: [{ job: 'walked', key: 'p1', part: 81, whose: 'user' }] };
    const own = { parts: [{ job: 'walked', key: 'p1', part: 7, whose: 'drydock' }] };
    const record = { rooms: { 'room-1': user, 'room-2': own }, links: {} } as unknown as api.RoomsEntry;
    expect(madeBy(['read:81', 'room-2', 'read:90'], record)).toEqual({ here: ['room-2'], kept: ['room-1'], untracked: ['read:90'] });
  });

  it("a room taken over by a step whose list isn't here yet is neither asked about nor taken over again", async () => {
    const ask = vi.fn(async () => 1);
    vi.stubGlobal('window', { drydock: { ask } });
    const t = tab();
    const host = t.d.host() as unknown as { companion: unknown };
    host.companion = { ...api.EMPTY_COMPANION, rooms: { rooms: { 'room-1': { parts: [{ job: 'walked', key: 'p1', part: 81, whose: 'user' }] } }, links: {} } };
    const step = api.setRoom(81, { crew: true });
    expect(await commitRooms(t.d, 'Set crew use', ['read:81'], [step])).toBe(true);
    expect(ask).not.toHaveBeenCalled();
    const sent = (t.edit.mock.calls as unknown as [string, readonly api.Edit[]][])[0]![1];
    expect(sent.filter((e) => JSON.stringify(e).includes('adoptRoom'))).toEqual([]);
  });

  it('a new shape by hand takes the walked space made elsewhere along only when Preferences say so, in the preview and in the step', async () => {
    expect(DEFAULT_SETTINGS.resizeWalked).toBe('leave');
    const by = { walkedToo: true };
    const run = {} as api.Run, shape = {} as api.RoomSpec;
    const hand = [api.resizeRoom(81, 'p1.1', 3), api.reshapeRoom(81, shape), api.editCorridor(81, run), api.moveRooms([81], api.identity())];
    for (const [is, want] of [
      ['leave', hand],
      ['remake', [api.resizeRoom(81, 'p1.1', 3, by), api.reshapeRoom(81, shape, by), api.editCorridor(81, run, by), hand[3]]],
    ] as const) {
      settings.resizeWalked = is;
      const t = tab();
      const note = 'The walkable space of Cabin was a part of your own. Drydock made it again to fit the room, so its old shape is gone. Undo brings it back.';
      t.edit.mockResolvedValue({ notes: is === 'remake' ? [note] : [] });
      const drag = new EditDrag<number>(t.d, { rooms: ['a'], label: () => 'Resize room', edits: () => hand });
      drag.to(1);
      const shown = (t.d.host() as unknown as { preview: { mock: { calls: unknown[][] } } }).preview.mock.calls[0]![0];
      expect(shown).toEqual(want);
      expect(await commitRooms(t.d, 'Resize room', ['a'], hand)).toBe(true);
      expect((t.edit.mock.calls as unknown as [string, unknown][])[0]![1]).toEqual(want);
      expect(t.said.map((x) => x[0])).toEqual(is === 'remake' ? [note] : []);
    }
    settings.resizeWalked = 'leave';
  });
});

// SPDX-License-Identifier: MIT
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { crashLoopMessage, findRecovery, isRecoveryName, recoveryPathFor, RecoveryKeeper, sourceNameOf, tooManyCrashes, unsavedRecoveryName } from '../src/main/recovery';
import { RecoveryTrust } from '../src/main/recovery-trust';
import { TEXT } from '../src/shared/text';
import { sampleBytes } from './helpers/sample';
import { textBehind, textInside } from './helpers/inside';

describe('recovery copies', () => {
  let base: string;
  let root: string;
  let fallbackDir: string;
  let p: string;
  let original: Buffer;
  const snap = new Uint8Array([7, 7, 7, 1, 2, 3]);
  let seq: number;
  let companion: string | null | undefined;
  /** The next snapshots say their companion left something out. */
  let leftOutNow: boolean;
  let writes: { path: string; bytes: Uint8Array }[];
  let said: string[];
  let failing: { dir: string; code: string } | null;
  /** Each write waits a turn before it lands, as writeFileAtomic does. */
  let slowWrites: boolean;
  let shot: Uint8Array;
  /** Every write fails. */
  let failAll: boolean;
  /** The next snapshot waits until this is called. */
  let holdSnapshot: (() => void) | null;
  let snapshotGate: Promise<void> | null;
  let k: RecoveryKeeper;
  const nextSeq = (): void => void (seq += 1);
  const failWritesUnder = (dir: string, code: string): void => void (failing = { dir, code });
  const settle = (): Promise<void> => k.settled();
  const keeper = (claims?: Set<string>): RecoveryKeeper =>
    new RecoveryKeeper({
      snapshot: async () => {
        const gate = snapshotGate;
        snapshotGate = null;
        if (gate) await gate;
        return { bytes: shot, seq, ...(companion === undefined ? {} : { companionText: companion }), ...(leftOutNow ? { companionLeftOut: ['textures'] as const } : {}) };
      },
      ...(claims ? { claims } : {}),
      write: async (path, bytes) => {
        if (slowWrites) await new Promise<void>((r) => setImmediate(r));
        if (failAll) throw Object.assign(new Error('EIO: refused'), { code: 'EIO' });
        if (failing && dirname(path) === failing.dir) throw Object.assign(new Error(`${failing.code}: refused`), { code: failing.code });
        mkdirSync(dirname(path), { recursive: true });
        writeFileSync(path, bytes);
        writes.push({ path, bytes });
      },
      remove: async (path) => rmSync(path, { force: true }),
      exists: (path) => existsSync(path),
      fallbackDir,
      say: (t) => said.push(t),
    });

  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-recovery-'));
    root = join(base, 'project');
    fallbackDir = join(base, 'settings', 'recovery');
    mkdirSync(root);
    p = join(root, 'Ship.SoH');
    original = Buffer.from(sampleBytes());
    writeFileSync(p, original);
    seq = 1;
    companion = undefined;
    leftOutNow = false;
    writes = [];
    said = [];
    failing = null;
    slowWrites = false;
    shot = snap;
    failAll = false;
    holdSnapshot = null;
    snapshotGate = null;
    k = keeper();
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  it('a dirty design gets a copy beside it, and the design file is not touched', async () => {
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    expect(readFileSync(join(root, 'Ship.recovery.SoH'))).toEqual(Buffer.from(snap)); expect(readFileSync(p)).toEqual(original);
    expect(k.path).toBe(join(root, 'Ship.recovery.SoH'));
    expect(recoveryPathFor(join(root, 'Lower.soh'))).toBe(join(root, 'Lower.recovery.SoH'));
  });

  it('removing a copy removes its trust record', async () => {
    const file = join(base, 'settings', 'recovery-trust.json');
    const trust = new RecoveryTrust(file, 'win32');
    const text = '{"drydock":1}\n';
    const withTrust = new RecoveryKeeper({
      snapshot: async () => ({ bytes: shot, seq, companionText: text }),
      write: async (path, bytes) => void (mkdirSync(dirname(path), { recursive: true }), writeFileSync(path, bytes)),
      remove: async (path) => rmSync(path, { force: true }),
      exists: (path) => existsSync(path),
      fallbackDir, say: () => undefined, trust,
    });
    withTrust.state({ path: p, name: 'Ship', dirty: true }, root); await withTrust.tick(); await withTrust.settled();
    const copy = join(root, 'Ship.recovery.SoH');
    expect(textBehind(copy, shot.length)).toBe(text);
    expect(new RecoveryTrust(file, 'win32').trusts(text)).toBe(true);
    withTrust.state({ path: p, name: 'Ship', dirty: false }, root); await withTrust.settled();
    expect(existsSync(copy)).toBe(false);
    expect(new RecoveryTrust(file, 'win32').trusts(text)).toBe(false);
    expect(JSON.parse(readFileSync(file, 'utf8'))).toEqual({});
  });

  it('the trust record of a copy goes only once the copy is gone, and an older companion beside it goes too', async () => {
    const trust = new RecoveryTrust(join(base, 'settings', 'trust.json'));
    let stuck = true;
    const order: string[] = [];
    const kept = new RecoveryKeeper({
      snapshot: async () => ({ bytes: snap, seq: 1, companionText: '{"a":1}' }), fallbackDir, exists: (path) => existsSync(path), say: () => undefined, log: () => undefined,
      write: async (path, bytes) => { mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, bytes); },
      remove: async (path) => { if (stuck && path.endsWith('.SoH')) throw new Error('held'); order.push(path.endsWith('.json') ? 'companion' : 'copy'); rmSync(path, { force: true }); },
      trust: { expect: (a, b) => trust.expect(a, b), record: (a, b) => trust.record(a, b), remove: (path) => { order.push('record'); trust.remove(path); } },
    });
    const c = join(root, 'Ship.recovery.SoH');
    kept.state({ path: p, name: 'Ship', dirty: true }, root); await kept.tick();
    // The copy can't be removed: it stays trusted, so it can still be restored whole.
    await kept.discard();
    expect(order).toEqual(['companion', 'record']);
    expect(trust.trusts('{"a":1}')).toBe(true);
    stuck = false;
    rmSync(c);
    kept.state({ path: p, name: 'Ship', dirty: true }, root); await kept.tick();
    order.length = 0;
    await kept.discard();
    expect(order).toEqual(['copy', 'record', 'companion', 'record']);
    expect(trust.trusts('{"a":1}')).toBe(false);
  });

  it('while a companion is being written, the text before and the new one are both trusted, and then only the new', () => {
    const trust = new RecoveryTrust(join(base, 'settings', 'trust.json'));
    const texts = (): boolean[] => ['one', 'two', 'three'].map((x) => new RecoveryTrust(join(base, 'settings', 'trust.json')).trusts(x));
    trust.expect('/a.json', 'one'); expect(texts()).toEqual([true, false, false]);
    trust.record('/a.json', 'one');
    trust.expect('/a.json', 'two'); expect(texts()).toEqual([true, true, false]);
    trust.record('/a.json', 'two'); expect(texts()).toEqual([false, true, false]);
    trust.expect('/a.json', 'three'); trust.remove('/a.json'); expect(texts()).toEqual([false, false, false]);
  });

  it('a write that fails puts the record back as it was before it', () => {
    const file = join(base, 'settings', 'trust.json');
    const trust = new RecoveryTrust(file);
    const texts = (): boolean[] => ['one', 'two', 'three'].map((x) => new RecoveryTrust(file).trusts(x));
    trust.expect('/a.json', 'one')();
    expect(texts()).toEqual([false, false, false]);
    expect(JSON.parse(readFileSync(file, 'utf8'))).toEqual({});
    trust.record('/a.json', 'one');
    trust.expect('/a.json', 'two')();
    trust.expect('/a.json', 'three')();
    expect(texts()).toEqual([true, false, false]);
    // Drydock stopped while 'two' was being written: either may be on disk, and a refused write after it changes neither.
    trust.expect('/a.json', 'two');
    trust.expect('/a.json', 'three')();
    expect(texts()).toEqual([true, true, false]);
  });

  it("a snapshot that can't be made says that no copy was kept, once, and the next one is tried", async () => {
    let failing = true;
    const kept = new RecoveryKeeper({
      snapshot: async () => { if (failing) throw new Error('Invalid string length'); return { bytes: snap, seq: 1, companionText: null }; },
      write: async (path, bytes) => void writeFileSync(path, bytes), remove: async (path) => rmSync(path, { force: true }), exists: (path) => existsSync(path),
      fallbackDir, say: (m) => said.push(m), log: () => undefined,
    });
    kept.state({ path: p, name: 'Ship', dirty: true }, root);
    await kept.tick(); await kept.tick();
    expect(said).toEqual([TEXT.recovery.notKept('Ship')]);
    failing = false;
    await kept.tick();
    expect(existsSync(join(root, 'Ship.recovery.SoH'))).toBe(true);
  });

  it('a late copy after a crash says what it leaves out too', async () => {
    k.state({ path: p, name: 'Ship', dirty: true }, root); await settle();
    companion = '{}'; leftOutNow = true;
    let open!: () => void;
    snapshotGate = new Promise((r) => { open = r; });
    const late = k.crashFlush();
    k.release();
    open();
    expect((await late).wrote).toBe(true);
    expect(said).toEqual([TEXT.recovery.textureListLeftOut]);
  });

  it('a copy that leaves out only the texture list says the words for that', () => {
    expect(TEXT.recovery.leftOut(['textures'])).toBe(TEXT.recovery.textureListLeftOut);
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('what a copy leaves out is named in one notice', () => {
    expect(TEXT.recovery.leftOut(['props'])).toContain('The placed props in this design');
    expect(TEXT.recovery.leftOut(['library', 'props', 'textures'])).toContain('The texture list, placed props and prop library in this design');
    expect(TEXT.recovery.leftOut(['layers'])).toMatch(/^This design has more unsaved paint/);
  });

  it('no change since the last copy writes nothing; a clean design removes it', async () => {
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick(); await k.tick(); expect(writes.length).toBe(1); // the snapshot's seq is the same
    k.state({ path: p, name: 'Ship', dirty: false }, root); await settle(); expect(existsSync(join(root, 'Ship.recovery.SoH'))).toBe(false);
    expect(readFileSync(p)).toEqual(original);
  });

  it("an unsaved design's copy goes to the project folder, and two of one name get two files", async () => {
    expect(unsavedRecoveryName('Untitled', () => false)).toBe('Untitled (unsaved).recovery.SoH');
    expect(unsavedRecoveryName('Untitled', (f) => f === 'Untitled (unsaved).recovery.SoH')).toBe('Untitled (unsaved 2).recovery.SoH');
    expect(unsavedRecoveryName('a:b?*', () => false)).toBe('a_b__ (unsaved).recovery.SoH');
    expect(unsavedRecoveryName('dots. . ', () => false)).toBe('dots (unsaved).recovery.SoH');
    expect(unsavedRecoveryName('', () => false)).toBe(`${TEXT.document.untitled} (unsaved).recovery.SoH`);
    // two windows on one project, both Untitled: the second keeper sees the first one's file and takes the next name
    const k2 = keeper();
    k.state({ path: null, name: 'Untitled', dirty: true }, root); await k.tick();
    k2.state({ path: null, name: 'Untitled', dirty: true }, root); await k2.tick();
    expect(writes.map((w) => w.path)).toEqual([join(root, 'Untitled (unsaved).recovery.SoH'), join(root, 'Untitled (unsaved 2).recovery.SoH')]);
    // with no project folder, the copy goes to the settings folder
    const k3 = keeper();
    k3.state({ path: null, name: 'Loose', dirty: true }, null); await k3.tick();
    expect(writes.at(-1)!.path).toBe(join(fallbackDir, 'Loose (unsaved).recovery.SoH'));
    expect(said).toEqual([]);
    expect(sourceNameOf('Untitled (unsaved 2).recovery.SoH')).toBe('Untitled');
    expect(sourceNameOf(join(root, 'Ship.recovery.SoH'))).toBe('Ship');
  });

  it("a folder that can't be written sends the copy to the settings folder and says so once", async () => {
    failWritesUnder(root, 'EACCES'); k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick(); nextSeq(); await k.tick();
    expect(writes.map((w) => dirname(w.path))).toEqual([join(fallbackDir), join(fallbackDir)]); expect(said).toEqual([TEXT.recovery.elsewhere(writes[0]!.path)]);
    expect(isRecoveryName(writes[0]!.path)).toBe(true);
    expect(readFileSync(p)).toEqual(original);
    // a clean design removes the copy where it went
    k.state({ path: p, name: 'Ship', dirty: false }, root); await settle();
    expect(existsSync(writes[0]!.path)).toBe(false);
  });

  it('only a copy newer than the design is offered', async () => {
    writeFileSync(join(root, 'Ship.recovery.SoH'), snap);
    utimesSync(join(root, 'Ship.recovery.SoH'), 1000, 1000); utimesSync(p, 2000, 2000); expect(await findRecovery(p)).toBeNull();
    utimesSync(join(root, 'Ship.recovery.SoH'), 3000, 3000);
    expect(await findRecovery(p)).toEqual({ path: join(root, 'Ship.recovery.SoH'), bytes: new Uint8Array(snap), savedAt: 3000 * 1000, inside: false });
    expect(await findRecovery(join(root, 'None.SoH'))).toBeNull();
  });

  it("a released copy outlives the reloaded page's first clean state", async () => {
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick(); k.release();
    k.state({ path: null, name: 'Untitled', dirty: false }, root); await settle();
    expect(existsSync(join(root, 'Ship.recovery.SoH'))).toBe(true); expect(k.path).toBeNull();
  });

  it('Save As moves on from the old copy', async () => {
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    k.state({ path: join(root, 'Other.SoH'), name: 'Other', dirty: false }, root); await settle();
    expect(existsSync(join(root, 'Ship.recovery.SoH'))).toBe(false); expect(k.path).toBe(join(root, 'Other.recovery.SoH'));
  });

  it('the companion text is kept inside the copy and offered with it', async () => {
    companion = '{"version":1,"names":{"0":"Bridge"}}';
    shot = sampleBytes();
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    expect(textInside(join(root, 'Ship.recovery.SoH'))).toBe(companion);
    expect(readFileSync(p)).toEqual(original); // nor is anything put in the design's own file
    utimesSync(p, 1000, 1000);
    expect((await findRecovery(p))?.companionText).toBe(companion);
    k.state({ path: p, name: 'Ship', dirty: false }, root); await settle();
    expect(existsSync(join(root, 'Ship.recovery.SoH'))).toBe(false);
  });

  it('a copy that leaves out the texture list says so once per design, from a snapshot or the page, with the copy still written', async () => {
    const leftOut = (): void => void (companion = '{}', leftOutNow = true);
    leftOut();
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    expect(said).toEqual([TEXT.recovery.textureListLeftOut]);
    expect(existsSync(join(root, 'Ship.recovery.SoH'))).toBe(true);
    // A second copy, from a snapshot or from the page, doesn't say it again.
    nextSeq(); await k.tick();
    await k.writeNow(new Uint8Array([9, 9]), '{}', ['textures']);
    expect(writes.length).toBe(3); // three copies, each with its companion inside
    expect(said).toHaveLength(1);
    // Another design is told again.
    const other = join(root, 'Other.SoH');
    writeFileSync(other, original);
    k.state({ path: other, name: 'Other', dirty: true }, root); nextSeq(); await k.tick();
    expect(said).toEqual([TEXT.recovery.textureListLeftOut, TEXT.recovery.textureListLeftOut]);
  });

  it("the page's own bytes are written when the worker is gone, with the companion it kept", async () => {
    k.state({ path: p, name: 'Ship', dirty: true }, root);
    await k.writeNow(new Uint8Array([9, 9]), 'companion text');
    expect(readFileSync(join(root, 'Ship.recovery.SoH')).subarray(0, 2)).toEqual(Buffer.from([9, 9]));
    expect(textBehind(join(root, 'Ship.recovery.SoH'), 2)).toBe('companion text');
    // the next tick writes the new worker's snapshot even at a seq the old worker had reached
    await k.tick();
    expect(readFileSync(join(root, 'Ship.recovery.SoH'))).toEqual(Buffer.from(snap));
  });

  it("Don't save removes the copy; an adopted copy is the window's and goes at its save", async () => {
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    await k.discard();
    expect(existsSync(join(root, 'Ship.recovery.SoH'))).toBe(false);
    const found = join(root, 'Old (unsaved).recovery.SoH');
    writeFileSync(found, snap);
    k.state({ path: null, name: 'Old', dirty: true }, root); k.adopt(found); nextSeq(); await k.tick();
    expect(writes.at(-1)!.path).toBe(found);
    k.state({ path: join(root, 'Old.SoH'), name: 'Old', dirty: false }, root); await settle();
    expect(existsSync(found)).toBe(false);
  });
  it('two unsaved windows ticking at once get two copy names', async () => {
    slowWrites = true;
    const shared = new Set<string>();
    const a = keeper(shared);
    const b = keeper(shared);
    a.state({ path: null, name: 'Untitled', dirty: true }, root);
    b.state({ path: null, name: 'Untitled', dirty: true }, root);
    await Promise.all([a.tick(), b.tick()]);
    const paths = writes.map((w) => w.path);
    expect(new Set(paths).size).toBe(2);
    expect(paths.sort()).toEqual([join(root, 'Untitled (unsaved 2).recovery.SoH'), join(root, 'Untitled (unsaved).recovery.SoH')]);
  });

  it('a copy kept in the settings folder is offered, and two designs of one name from two folders get two copies', async () => {
    const root2 = join(base, 'other');
    mkdirSync(root2);
    const p2 = join(root2, 'Ship.SoH');
    writeFileSync(p2, original);
    failWritesUnder(root, 'EACCES');
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    failing = { dir: root2, code: 'EROFS' };
    const k2 = keeper();
    shot = new Uint8Array([2, 2]);
    k2.state({ path: p2, name: 'Ship', dirty: true }, root2); await k2.tick();
    expect(writes.map((w) => dirname(w.path))).toEqual([fallbackDir, fallbackDir]);
    expect(writes[0]!.path).not.toBe(writes[1]!.path);
    expect(sourceNameOf(writes[0]!.path)).toBe('Ship');
    utimesSync(p, 1000, 1000); utimesSync(p2, 1000, 1000);
    expect(await findRecovery(p, fallbackDir)).toMatchObject({ path: writes[0]!.path, bytes: new Uint8Array(snap) });
    expect(await findRecovery(p2, fallbackDir)).toMatchObject({ path: writes[1]!.path, bytes: new Uint8Array([2, 2]) });
  });

  it('after a crash reload an earlier copy is not written over, and the notice is said again', async () => {
    failWritesUnder(root, 'EACCES');
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    const before = writes[0]!.path;
    k.release();
    utimesSync(p, 1000, 1000);
    shot = new Uint8Array([5, 5]); nextSeq();
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    expect(readFileSync(before)).toEqual(Buffer.from(snap));
    expect(writes.at(-1)!.path).not.toBe(before);
    expect(said).toEqual([TEXT.recovery.elsewhere(before), TEXT.recovery.elsewhere(writes.at(-1)!.path)]);
    // and the same beside the design: the copy from before the crash stays until it is answered for
    failing = null;
    const k3 = keeper();
    const q = join(root, 'Probe.SoH');
    writeFileSync(q, original); utimesSync(q, 1000, 1000);
    shot = snap;
    k3.state({ path: q, name: 'Probe', dirty: true }, root); await k3.tick();
    k3.release();
    shot = new Uint8Array([6]); nextSeq();
    k3.state({ path: q, name: 'Probe', dirty: true }, root); await k3.tick();
    expect(readFileSync(join(root, 'Probe.recovery.SoH'))).toEqual(Buffer.from(snap));
  });

  it("the keeper removes only copies it wrote; a user's own file of that name stays", async () => {
    const theirs = join(root, 'Ship.recovery.SoH');
    writeFileSync(theirs, 'theirs');
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    expect(readFileSync(theirs, 'utf8')).toBe('theirs');
    const ours = writes[0]!.path;
    expect(ours).not.toBe(theirs);
    expect(said).toEqual([TEXT.recovery.elsewhereTaken(ours, theirs)]);
    k.state({ path: p, name: 'Ship', dirty: false }, root); await settle();
    expect(readFileSync(theirs, 'utf8')).toBe('theirs');
    expect(existsSync(ours)).toBe(false);
    k.state({ path: join(root, 'Other.SoH'), name: 'Other', dirty: false }, root); await settle();
    await k.discard();
    expect(readFileSync(theirs, 'utf8')).toBe('theirs');
  });

  it('a held copy that has gone from disk is written again at the next tick', async () => {
    k.state({ path: p, name: 'Ship', dirty: true }, root); await k.tick();
    rmSync(join(root, 'Ship.recovery.SoH'));
    await k.tick();
    expect(readFileSync(join(root, 'Ship.recovery.SoH'))).toEqual(Buffer.from(snap));
  });

  it('a second crash within a minute is one too many', () => {
    expect(tooManyCrashes([], 100_000)).toBe(false);
    expect(tooManyCrashes([50_000], 100_000)).toBe(true);
    expect(tooManyCrashes([30_000], 100_000)).toBe(false);
  });
  it('a snapshot that comes after release is still written, as a copy the keeper no longer holds', async () => {
    snapshotGate = new Promise<void>((r) => (holdSnapshot = r));
    k.state({ path: p, name: 'Ship', dirty: true }, root);
    const late = k.crashFlush();
    await new Promise<void>((r) => setImmediate(r));
    k.release();
    holdSnapshot!();
    expect(await late).toEqual({ copy: join(root, 'Ship.recovery.SoH'), wrote: true, dirty: true });
    expect(readFileSync(join(root, 'Ship.recovery.SoH'))).toEqual(Buffer.from(snap));
    expect(k.path).toBeNull();
    k.state({ path: null, name: 'Untitled', dirty: false }, root); await settle();
    expect(existsSync(join(root, 'Ship.recovery.SoH'))).toBe(true);
  });

  it('a copy that can be written nowhere is said plainly, and the crash flush says so', async () => {
    failAll = true;
    k.state({ path: p, name: 'Ship', dirty: true }, root);
    expect(await k.crashFlush()).toEqual({ copy: null, wrote: false, dirty: true });
    expect(said).toEqual([TEXT.recovery.notKept('Ship')]);
    nextSeq(); await k.tick();
    expect(said).toEqual([TEXT.recovery.notKept('Ship')]); // said once until a copy is written again
    // a clean design's crash flush has nothing to write
    const k2 = keeper();
    k2.state({ path: p, name: 'Ship', dirty: false }, root);
    expect(await k2.crashFlush()).toEqual({ copy: null, wrote: false, dirty: false });
  });

  it("a crash loop's message goes by whether the design had unsaved changes, and names the tab's design", () => {
    expect(crashLoopMessage({ name: 'A', dirty: false, copy: null })).toBe(TEXT.recovery.crashLoopNothing('A'));
    expect(crashLoopMessage({ name: 'A', dirty: true, copy: '/x/A.recovery.SoH' })).toBe(TEXT.recovery.crashLoop('A', '/x/A.recovery.SoH'));
    expect(crashLoopMessage({ name: 'A', dirty: true, copy: null })).toBe(TEXT.recovery.crashLoopLost('A'));
  });

  it('closing the window lets go of its names', async () => {
    const shared = new Set<string>();
    const a = keeper(shared);
    a.state({ path: null, name: 'Untitled', dirty: true }, root); await a.tick();
    expect(shared.size).toBeGreaterThan(0);
    a.dispose();
    expect(shared.size).toBe(0);
    expect(existsSync(join(root, 'Untitled (unsaved).recovery.SoH'))).toBe(true);
  });
});

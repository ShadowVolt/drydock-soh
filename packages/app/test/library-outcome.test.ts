// SPDX-License-Identifier: MIT
// The hook's answers in plain words (Systems S1 Task 7, after the 12-07 library plan's Task 3): each case one sentence
// of its own, the game's report as plain lines, and the list as the panel shows it. Results are untrusted input.
import { describe, expect, it } from 'vitest';
import { listOf, outcomeOf, reportLines } from '../src/main/library/outcome';
import type { HookResult } from '../src/shared/library';
import { TEXT } from '../src/shared/text';

const r = (o: Record<string, unknown>): HookResult => ({ id: 'dd-1', ok: true, ...o }) as HookResult;
const passed = (o: Record<string, unknown> = {}) => r({ op: 'finalize', passed: true, sizeOk: true, saveCalled: true, runMode: 2, designName: 'Runner', messages: '<b>Hull</b> ok', thumbnail: { origin: 'this file' }, ...o });

describe('the hook outcomes', () => {
  it('every outcome case is one sentence of its own', () => {
    const cases: [ReturnType<typeof outcomeOf>, string, string][] = [
      [outcomeOf('finalize', r({ ok: false, expired: true, error: 'x' })), 'refused', TEXT.library.expired],
      [outcomeOf('finalize', r({ ok: false, error: 'Unknown op "finalize". Use …' })), 'refused', TEXT.library.tooOld],
      [outcomeOf('finalize', r({ ok: false, error: 'The hook refused this client: unknown build' })), 'refused', 'The hook refused this client: unknown build'],
      [outcomeOf('finalize', r({ ok: false, error: 'The game isn’t showing the designer.' })), 'notDone', 'The game isn’t showing the designer.'],
      [outcomeOf('finalize', passed({ designChangedDuringLoad: true })), 'notDone', TEXT.library.changedDuringLoad],
      [outcomeOf('finalize', passed({ cancelled: true, note: 'You said no to Save to library.' })), 'notDone', TEXT.library.notSaved('You said no to Save to library.')],
      [outcomeOf('finalize', passed({ cancelled: true })), 'notDone', TEXT.library.notSavedNoNote],
      [outcomeOf('finalize', passed({ passed: false, saveCalled: false })), 'notDone', TEXT.library.didntPass],
      [outcomeOf('finalize', passed({ sizeOk: false })), 'notDone', TEXT.library.tooLarge],
      [outcomeOf('finalize', passed({ runMode: 6 })), 'done', TEXT.library.offlineSave],
      [outcomeOf('finalize', passed()), 'done', TEXT.library.sent('Runner')],
      [outcomeOf('finalize', passed({ designName: undefined }), 'Runner.final.SoH'), 'done', TEXT.library.sent('Runner.final.SoH')],
      [outcomeOf('media-save', r({ sent: true, serverOutcome: 'saved' })), 'done', TEXT.library.media.saved],
      [outcomeOf('media-save', r({ sent: true, serverOutcome: 'noFreeSpace' })), 'notDone', TEXT.library.media.noFreeSpace],
      [outcomeOf('media-save', r({ sent: true, serverOutcome: null, note: 'No reply from the server within 20 s.' })), 'notDone', 'No reply from the server within 20 s.'],
      [outcomeOf('media-save', r({ sent: true, serverOutcome: 'toString' })), 'notDone', TEXT.library.noAnswer],
      [outcomeOf('library-export', r({ written: true, file: 'C:/Windows/evil.SoH' }), 'From the library.SoH'), 'done', TEXT.library.wrote('From the library.SoH')],
      [outcomeOf('library-export', r({ written: false })), 'notDone', TEXT.library.notWritten],
    ];
    for (const [got, kind, text] of cases) {
      expect(got.kind, text).toBe(kind);
      expect(got.text).toBe(text);
      expect(got.text).not.toContain('\u2014');
    }
    // The report's lines and the thumbnail's origin go under a sent design.
    expect(outcomeOf('finalize', passed()).lines).toEqual(['Hull ok', TEXT.library.origin.thisFile]);
    expect(outcomeOf('finalize', passed({ thumbnail: { origin: 'another file' } })).lines).toContain(TEXT.library.origin.anotherFile);
    // An export's sentence never names a path from the result.
    expect(outcomeOf('library-export', r({ written: true, fileDesignName: 'C:/Windows/x' }), 'Mine.SoH').text).not.toContain('Windows');
  });

  it('the hook\'s own sentences are one plain line', () => {
    const o = outcomeOf('finalize', r({ ok: false, error: `line one\nline two\u0007 ${'x'.repeat(1000)}` }));
    expect(o.text).not.toMatch(/[\n\u0007]/);
    expect(o.text.length).toBeLessThanOrEqual(300);
    expect(outcomeOf('finalize', r({ ok: false, error: 42 })).text).toBe(TEXT.library.noAnswer);
  });

  it('the finalize report is plain lines', () => {
    expect(reportLines('<b>Hull</b> &amp; frame<br>ok<p></p>')).toEqual(['Hull & frame', 'ok']);
    expect(reportLines('<script>alert(1)</script><style>p{}</style><p>Mass: 1,200 t</p><img src="file:///C:/x.png" onerror="x()">')).toEqual(['Mass: 1,200 t']);
    expect(reportLines('<a href="http://example.com">link</a> &lt;b&gt;not bold&lt;/b&gt; &#65;&#x42; &#0; &bogus;')).toEqual(['link b not bold /b AB &bogus;']);
    expect(reportLines('<table><tr><td>A</td><td>1</td></tr><tr><td>B</td></tr></table>')).toEqual(['A1', 'B']);
    expect(reportLines(Array.from({ length: 20 }, (_, i) => `line ${i}`).join('<br>'))).toHaveLength(8);
    expect(reportLines(7)).toEqual([]);
    expect(reportLines('<b')).toEqual([]);
    for (const line of reportLines('<p>a<b>b</b><i\n>c</i><!-- x --><div>d</div>')) expect(line).not.toMatch(/[<>]/);
  });

  it('block tags with attributes still break lines, as before', () => {
    expect(reportLines('<p class="x">A</p><div style="color:red">B</div><h2 id=t>T</h2><table border=1><tr bgcolor="#fff"><td>C</td></tr></table><li value=2>D')).toEqual(['A', 'B', 'T', 'C', 'D']);
    expect(reportLines('<P ALIGN=center>Mass</P>\n<DIV>Hull &amp; frame</DIV>')).toEqual(['Mass', 'Hull & frame']);
  });

  it('a 1 MB report of broken or hostile markup turns into text in time linear in its length', () => {
    const mb = 1_000_000;
    const shapes: Record<string, string> = {
      'block openers with no end': '<p '.repeat(mb / 3),
      'tag openers with no end': '<a'.repeat(mb / 2),
      'comments with no end': '<!--'.repeat(mb / 4),
      'scripts with no end': '<script'.repeat(mb / 7),
      'block closers with no end': '</p '.repeat(mb / 4),
      'references with no end': '&#x'.repeat(mb / 3),
      'an ordinary report, many times': '<p>Mass: 1,200 t<br>Hull &amp; frame</p>'.repeat(mb / 40),
    };
    for (const [name, html] of Object.entries(shapes)) {
      const t0 = performance.now();
      const lines = reportLines(html);
      const ms = performance.now() - t0;
      expect(ms, `${name}: ${ms.toFixed(1)} ms`).toBeLessThan(100);
      for (const line of lines) expect(line).not.toMatch(/[<>]/);
    }
  });

  it('an empty first list is not "no designs"', () => {
    const first = listOf(r({ ok: false, error: 'No list came.', oneMoreAllowed: true, count: 0 }), () => null);
    expect(first).toEqual({ designs: [], text: TEXT.library.loadingStarted, nextIsRefresh: false });
    const second = listOf(r({ ok: false, error: 'The list is empty. Press Refresh Blueprints in the game.', oneMoreAllowed: false }), () => null);
    expect(second).toEqual({ designs: [], text: 'The list is empty. Press Refresh Blueprints in the game.', nextIsRefresh: true });
  });

  it('a list keeps the hook\'s order, plain text, and only the pictures the client reads', () => {
    const asked: unknown[] = [];
    const v = listOf(
      r({ mayBeIncomplete: true, designs: [
        { id: 7, name: 'Runner', stateName: 'Final', architect: 'Someone', thumbnail: 'dd-1-7.png' },
        { id: 3, name: 'Old\nname', stateName: 'Edit', architect: 5, thumbnail: '../../settings.png' },
        { id: 'x', name: 'bad id' },
        null,
        { id: 9, name: 'No picture' },
      ] }),
      (n) => {
        asked.push(n);
        return n === 'dd-1-7.png' ? new Uint8Array([1]) : null;
      },
    );
    expect(v.designs.map((d) => d.id)).toEqual([7, 3, 9]);
    expect(v.designs[0]).toEqual({ id: 7, name: 'Runner', state: 'Final', architect: 'Someone', thumbnail: new Uint8Array([1]) });
    expect(v.designs[1]).toMatchObject({ name: 'Old name', architect: '', thumbnail: null });
    expect(asked).toEqual(['dd-1-7.png', '../../settings.png']);
    expect(v.text).toBe(TEXT.library.incomplete);
    expect(listOf(r({ mayBeIncomplete: false, designs: [] }), () => null).text).toBeNull();
  });
});

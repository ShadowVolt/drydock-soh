// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { createRequire } from 'node:module';
import { APP_DESCRIPTIONS, APP_INSTRUCTIONS } from '../src/main/mcp-backend';
import { TEXT } from '../src/shared/text';
import * as api from '@drydock-soh/core/api';
import { ACTION_IDS, chordText, effectiveKeymap, KEYMAP, keymapOf, keysText, shownOf, withKeys } from '../src/shared/keys';

const require = createRequire(import.meta.url);

/** For checks of the English itself, and of names every translation keeps: they read the real texts only. */
const english = it.skipIf(process.env.DRYDOCK_OTHER_WORDS);
const key = (code: string, m: { ctrl?: boolean; shift?: boolean; alt?: boolean } = {}): string => chordText({ code, ...m });

/**
 * Every string in a TEXT branch: the plain strings, and each maker called with sample arguments (one 'Sample.SoH' per
 * parameter; a maker that needs another kind of argument adds its case here).
 */
function allStrings(node: unknown): string[] {
  if (typeof node === 'string') return [node];
  if (typeof node === 'function') {
    const f = node as (...a: unknown[]) => unknown;
    // Sample strings; a maker taking a list of names (closeWindowList) gets a list of them.
    let out: unknown;
    try {
      out = f(...Array.from({ length: f.length }, () => 'Sample.SoH'));
    } catch {
      out = f(...Array.from({ length: f.length }, () => ['Sample.SoH', 'Other.SoH']));
    }
    if (typeof out !== 'string') throw new Error(`a TEXT maker returned ${typeof out}, not a string`);
    return [out];
  }
  if (node && typeof node === 'object') return Object.values(node).flatMap(allStrings);
  throw new Error(`TEXT holds a ${typeof node}; it holds only strings, makers and branches of them`);
}

describe('text', () => {
  english('app text reads as a person wrote it', () => {
    const all = allStrings(TEXT);
    expect(all.length).toBeGreaterThan(0);
    for (const s of all) { // makers called with sample arguments
      expect(s).not.toMatch(/\b(silently|actually|really)\b/i);
      expect(s).not.toMatch(/[A-Za-z]:\\Users\\|\/home\//);
    }
  });

  const STEMS = 'organis|recognis|realis|optimis|minimis|maximis|normalis|summaris|customis|initialis|serialis|visualis|synchronis|finalis|prioritis|utilis|centralis|authoris|emphasis|standardis|categoris|specialis';
  const BRITISH = new RegExp(`\\b(colours?|coloured|favourite|behaviours?|neighbours?|honours?|labours?|greys?|greyed|centres?|centred|metres?|litres?|fibres?|theatres?|cancelled|cancelling|labelled|labelling|modelled|modelling|travelled|travelling|levelled|signalled|fuelled|catalogues?|dialogues?|analyse[sd]?|analysing|paralys(e|es|ed|ing)|catalys(e|es|ed|ing)|(hydro|electro)lys(e|es|ed|ing)|manoeuvr(e|es|ed|ing|able)|defence|offence|programmes?|judgement|ageing|artefacts?|whilst|amongst|learnt|spelt|(${STEMS})(e|es|ed|ing|ation))\\b`, 'i');

  english('app text has no em dash and no common British spelling (American spelling in user text)', () => {
    // The words checked: -our words, -ise verbs (a list of stems), -yse verbs, manoeuvre, -re endings, doubled l, grey, and a few others. Not
    // checked: "licence" as a noun is fine to skip, and "a X that Y" is not found by a pattern because any regex for it hits plain
    // sentences; that rule stays with the author and the reviewer.
    for (const s of allStrings(TEXT)) {
      expect(s).not.toContain('\u2014');
      expect(s).not.toMatch(BRITISH);
    }
  });

  it('the British spelling list finds the words it names, and leaves the American ones', () => {
    for (const w of ['manoeuvre', 'manoeuvres', 'manoeuvring is hard', 'analyse it', 'paralysed', 'catalysing', 'organise', 'colour', 'defence']) expect(w, w).toMatch(BRITISH);
    for (const w of ['maneuver', 'analyze', 'paralyzed', 'organize', 'color', 'defense', 'eyes', 'physics']) expect(w, w).not.toMatch(BRITISH);
  });

  it("the text Claude and the user read outside TEXT reads the same way: the launcher's message, the server's instructions, the file tools' descriptions", () => {
    const { NOT_RUNNING } = require('../launcher/drydock-mcp-app-core.cjs') as { NOT_RUNNING: string };
    const all = [NOT_RUNNING, APP_INSTRUCTIONS, ...Object.values(APP_DESCRIPTIONS)];
    // The file tools, finalize_design (the dialog runs in the page) and the four game library tools carry the app's own words.
    expect(Object.keys(APP_DESCRIPTIONS).sort()).toEqual(['finalize_design', 'list_library', 'media_save', 'new_design', 'open_design', 'open_from_library', 'save_design', 'save_to_library']);
    for (const s of all) {
      expect(typeof s).toBe('string');
      expect(s.length).toBeGreaterThan(0);
      expect(s).not.toMatch(/\b(silently|actually|really)\b/i);
      expect(s).not.toMatch(/[A-Za-z]:\\Users\\|\/home\//);
    }
  });
});

// The owner edits the wording in text.ts by hand, so the cases below hold what the words must carry (each argument, a
// key that follows the keymap, one against many, a word rule) and never a whole sentence.

/** `s` is non-empty and holds each of `parts`. */
function holds(s: string, ...parts: (string | number)[]): void {
  expect(s.length, s).toBeGreaterThan(0);
  for (const p of parts) expect(s, s).toContain(String(p));
}

/** A maker's text for one and for two, with the number taken out, differs: the noun follows the count. */
function countsNoun(f: (n: number) => string): void {
  holds(f(1), 1);
  holds(f(2), 2);
  expect(f(1).replace(/\b1\b/, '#')).not.toBe(f(2).replace(/\b2\b/, '#'));
}

describe('text makers', () => {
  it("the item panel's edit-mode row has one word for several points and another for one, as Blender's N panel", () => {
    for (const w of [TEXT.item.median, TEXT.item.point]) expect(w).toMatch(/^\S+$/);
    expect(TEXT.item.median).not.toBe(TEXT.item.point);
    for (const tip of [TEXT.item.medianTip, TEXT.item.pointTip]) {
      expect(tip.length).toBeGreaterThan(0);
      expect(tip.length).toBeLessThan(90);
      expect(tip).not.toMatch(/—|centre|(silently|actually|really)/i);
    }
    expect('editModeTip' in TEXT.item).toBe(false);
  });

  it('hiddenShown says how many hidden faces an edit showed again, one or many', () => {
    expect(TEXT.edit.hiddenShown(1).length).toBeGreaterThan(0); // one needn't say its count
    holds(TEXT.edit.hiddenShown(3), 3);
    holds(TEXT.edit.hiddenShown(12), 12);
    expect(TEXT.edit.hiddenShown(1)).not.toBe(TEXT.edit.hiddenShown(3));
    for (const s of [TEXT.edit.hiddenShown(1), TEXT.edit.hiddenShown(3)]) expect(s).not.toMatch(/—|\bany more\b|\b(silently|actually|really|colour|centre)\b/i);
  });

  it("edit mode's makers that take numbers carry their arguments, and the noun follows the count", () => {
    holds(TEXT.model.picked('Hull #7', 12, 'edges'), 'Hull #7', 12);
    countsNoun((n) => TEXT.model.picked('Hull #7', n, 'faces'));
    for (const m of ['points', 'edges', 'faces'] as const) holds(TEXT.model.picked('Hull #1', 0, m), 0);
    expect(new Set((['points', 'edges', 'faces'] as const).map((m) => TEXT.model.picked('Hull #1', 2, m))).size).toBe(3);
    expect('partNamed' in TEXT.model).toBe(false); // one name per part: partLabel's, as the status bar's
    holds(TEXT.model.linkedByMaterial(4), 4);
    expect(TEXT.model.linkedByMaterial(1)).not.toBe(TEXT.model.linkedByMaterial(2).replace('2', '1'));
    holds(TEXT.edit.slot(3, 'MetalPlateSquares'), 3, 'MetalPlateSquares');
    countsNoun(TEXT.edit.removedPoints);
    for (const s of [TEXT.model.picked('Hull #7', 12, 'edges'), TEXT.model.linkedByMaterial(4), ...allStrings(TEXT.model), ...allStrings(TEXT.edit)]) {
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
    }
  });

  it("the ship's directions carry the axis and sign, and name the sides as the game's grid does", () => {
    // The game's grid: +x starboard, -x port, +y fore, -y aft, +z up, -z down (the comment on TEXT.ship cites it).
    const sides = { x: ['port', 'starboard'], y: ['aft', 'fore'], z: ['down', 'up'] } as const;
    for (const axis of ['x', 'y', 'z'] as const) {
      holds(TEXT.ship.side(axis, 1), `+${axis}`);
      holds(TEXT.ship.side(axis, -1), `-${axis}`);
    }
    holds(TEXT.symmetry.halvesDiffer('Hull #7', TEXT.ship.side('x', 1), TEXT.ship.side('x', -1)), 'Hull #7', TEXT.ship.side('x', 1), TEXT.ship.side('x', -1));
    for (const s of [...allStrings(TEXT.ship), ...allStrings(TEXT.symmetry)]) expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
  });

  english("the ship's sides and axis choices use the game's side words", () => {
    const sides = { x: ['port', 'starboard'], y: ['aft', 'fore'], z: ['down', 'up'] } as const;
    for (const [k, tip] of [TEXT.symmetry.axisXTip, TEXT.symmetry.axisYTip, TEXT.symmetry.axisZTip].entries()) {
      const axis = (['x', 'y', 'z'] as const)[k]!;
      expect(TEXT.ship.side(axis, 1).toLowerCase()).toContain(sides[axis][1]);
      expect(TEXT.ship.side(axis, -1).toLowerCase()).toContain(sides[axis][0]);
      for (const word of sides[axis]) for (const s of [tip, TEXT.ship.axisName(k), TEXT.ship.axisTip(k)]) expect(s.toLowerCase()).toContain(word);
      expect(TEXT.ship.axisName(k)).toContain(axis.toUpperCase());
    }
    // The switch's tooltip names the kept side in ship terms, after core's plane.
    holds(TEXT.symmetry.onTip('x = 0 m, +x kept'), 'x = 0 m', TEXT.ship.side('x', 1));
    holds(TEXT.symmetry.onTip('y = -1.5 m, -y kept'), 'y = -1.5 m', TEXT.ship.side('y', -1));
  });

  it("the reference pictures' and the measure tool's makers carry their arguments", () => {
    holds(TEXT.reference.downscaled('side.png', [8000, 3000], [4096, 1536]), 'side.png', 8000, 3000, 4096, 1536);
    holds(TEXT.measure.distance('4.20 m', '0.00', '4.20', '0.00'), '4.20 m', '0.00', '4.20');
    // An angle is a number with one decimal and a degree sign.
    expect(TEXT.measure.angle(90)).toBe('90.0°');
    expect(TEXT.measure.angle(33.333)).toBe('33.3°');
    expect(TEXT.measure.missed.length).toBeGreaterThan(0);
    holds(TEXT.reference.missing('references/side.png'), 'references/side.png');
    for (const s of [...allStrings(TEXT.reference), ...allStrings(TEXT.measure), TEXT.reference.downscaled('a.png', [1, 2], [1, 2])]) {
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
    }
  });

  it("the memory note for many tabs carries the count", () => {
    holds(TEXT.tabs.many(7), 7);
    expect(TEXT.tabs.many(7)).not.toBe(TEXT.tabs.many(8));
    expect(TEXT.tabs.many(7)).not.toMatch(/—|\b(silently|actually|really)\b/i);
  });

  it('opening into tabs: no tab is ever reused, and the refusals name a tab, not a window', () => {
    expect('alreadyNew' in TEXT.tabs).toBe(false);
    expect(TEXT.keymap['file.open'].what).not.toMatch(/untouched|this tab/i);
    holds(TEXT.recovery.inUse('Skiff (unsaved).recovery.SoH'), 'Skiff (unsaved).recovery.SoH');
    holds(TEXT.files.openElsewhere('C:\\ships\\A.SoH'), 'C:\\ships\\A.SoH');
    for (const s of [TEXT.recovery.inUse('x'), TEXT.files.openElsewhere('x'), TEXT.keymap['file.open'].what]) {
      expect(s).not.toMatch(/—|\bwindow\b|\b(silently|actually|really)\b/i);
    }
  });

  it("Claude's file answers in tabs: the switch names the file, a failed open carries every line said, and a closed tab says tab", () => {
    holds(TEXT.claude.switchedTo('C:\\ships\\A.SoH'), 'C:\\ships\\A.SoH');
    holds(TEXT.claude.openFailed(['The file is missing.', 'Another line.']), 'The file is missing.', 'Another line.');
    holds(TEXT.claude.opened('C:\\ships\\A.SoH', ['A note.']), 'C:\\ships\\A.SoH', 'A note.');
    expect(TEXT.claude.opened('C:\\ships\\A.SoH', [])).toBe(TEXT.claude.opened('C:\\ships\\A.SoH'));
    holds(TEXT.reference.windowClosed('https://a.test/x.png'), 'https://a.test/x.png');
    holds(TEXT.checks.unavailable);
    expect('openElsewhere' in TEXT.claude).toBe(false);
    for (const s of [TEXT.claude.switchedTo('x'), TEXT.claude.openFailed(['x']), TEXT.claude.windowClosed, TEXT.reference.windowClosed('x'), TEXT.checks.unavailable, TEXT.prefs.claudeNote, TEXT.keymap['help.connectClaude'].what]) {
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
    }
    for (const s of [TEXT.claude.switchedTo('x'), TEXT.claude.windowClosed, TEXT.reference.windowClosed('x'), TEXT.checks.unavailable]) expect(s).not.toMatch(/\bwindow\b/);
  });

  it("Claude in a window with no tab: no design open there, and new_design or open_design start one", () => {
    holds(TEXT.claude.noDesign);
    expect(TEXT.claude.noDesign).not.toBe(TEXT.claude.noWindow);
    expect(TEXT.claude.noDesign).not.toMatch(/—|\b(silently|actually|really)\b|colour|licence/i);
    // A refused open_design there: new_design first, or the user's File › Open; request_file_access can't help there.
    holds(TEXT.claude.emptyHint);
    // The empty window itself closed while a call waited: a window, not a tab.
    holds(TEXT.claude.emptyWindowClosed);
    expect(TEXT.claude.emptyWindowClosed).not.toMatch(/\btab\b/);
    for (const s of [TEXT.claude.emptyHint, TEXT.claude.emptyWindowClosed]) {
      expect(s).not.toMatch(/request_file_access|—|\b(silently|actually|really)\b/i);
    }
  });

  english("Claude's lines for a window with no design name the tools that start one", () => {
    holds(TEXT.claude.noDesign, 'new_design', 'open_design');
    holds(TEXT.claude.emptyHint, 'new_design');
  });

  it("closing a window with unsaved tabs: one question, its detail one name a line, and the Save All button", () => {
    expect(TEXT.tabs.closeWindowAsk.length).toBeGreaterThan(0);
    expect(TEXT.tabs.closeWindowList(['Skiff', 'Untitled', 'Hauler'])).toBe('Skiff\nUntitled\nHauler');
    expect(TEXT.tabs.closeWindowList(['Skiff'])).toBe('Skiff');
    for (const s of [TEXT.buttons.saveAll, TEXT.tabs.closeWindowAsk]) expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
  });

  it("a crash loop's box names the tab's design and tells the user to close that tab, not the window", () => {
    holds(TEXT.recovery.crashLoop('Skiff', 'C:\\ships\\Skiff.recovery.SoH'), 'Skiff', 'C:\\ships\\Skiff.recovery.SoH');
    holds(TEXT.recovery.crashLoopLost('Skiff'), 'Skiff');
    holds(TEXT.recovery.crashLoopNothing('Skiff'), 'Skiff');
    for (const s of [TEXT.recovery.crashLoop('Skiff', 'x'), TEXT.recovery.crashLoopLost('Skiff'), TEXT.recovery.crashLoopNothing('Skiff')]) {
      expect(s).not.toMatch(/—|\bwindow\b|\b(silently|actually|really)\b/i);
    }
  });

  it("the start page: its words, and its buttons' tooltips name their keys through the keymap", () => {
    for (const s of [TEXT.empty.tagline, TEXT.empty.newDesign, TEXT.empty.open, TEXT.empty.newTip, TEXT.empty.openTip]) {
      expect(s.length).toBeGreaterThan(0);
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
    }
    holds(withKeys(TEXT.empty.newTip, KEYMAP), key('KeyN', { ctrl: true }));
    holds(withKeys(TEXT.empty.openTip, KEYMAP), key('KeyO', { ctrl: true }));
    const km = effectiveKeymap([{ action: 'file.open', context: 'window', chords: [{ code: 'KeyO', ctrl: true, alt: true }] }]);
    holds(withKeys(TEXT.empty.openTip, km), key('KeyO', { ctrl: true, alt: true }));
    expect(TEXT.empty.newTip).not.toBe(TEXT.empty.openTip);
    for (const s of [TEXT.empty.recentTitle, TEXT.empty.recentGone('Gone')]) {
      expect(s.length).toBeGreaterThan(0);
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
    }
    holds(TEXT.empty.recentGone('Gone'), 'Gone');
    expect(TEXT.empty.recentGone('A')).not.toBe(TEXT.empty.recentGone('B'));
    // Close Tab's line in F1 says the window stays.
    expect(TEXT.keymap['file.close'].what).not.toMatch(/closes the window/i);
    holds(TEXT.keymap['file.close'].what);
  });

  it('TEXT.about has a short heading a section, and names whom it credits', () => {
    // One heading a section, each short and different
    const heads = [TEXT.about.licenseTitle, TEXT.about.gameTitle, TEXT.about.openShoresTitle, TEXT.about.otherTitle];
    for (const h of heads) expect(h.split(' ').length, h).toBeLessThanOrEqual(4);
    expect(new Set(heads).size).toBe(heads.length);
    holds(TEXT.about.version('1.0.0', 'abc1234, 2026-12-14'), '1.0.0', 'abc1234, 2026-12-14');
    expect(TEXT.about.version('1', 'b')).not.toBe(TEXT.about.version('2', 'b'));
    expect(TEXT.about.version('1', 'a')).not.toBe(TEXT.about.version('1', 'b'));
    holds(TEXT.about.missing('NOTICE'), 'NOTICE');
    holds(TEXT.menu.about);
    for (const s of Object.values(TEXT.about).map((v) => (typeof v === 'function' ? (v as (...a: string[]) => string)('x', 'y') : v))) {
      expect(s, s).not.toMatch(/—|\b(silently|actually|really|licence)\b/i);
    }
  });

  english('TEXT.about names the parts it is built on, the license, and whom it credits', () => {
    holds(TEXT.about.otherLine, 'Electron', 'Chromium');
    holds(TEXT.about.unofficial, 'OpenShores', 'Hazeron Freehold LLC');
    // The credits name the original developer and the game's copyright holder as given (R6), and OpenShores.
    holds(TEXT.about.creditsGame, 'David Hoeft', 'Haxus', 'Hazeron Freehold LLC');
    holds(TEXT.about.creditsOpenShores, 'OpenShores');
    holds(TEXT.about.licenseLine, 'MIT');
  });

  it("the tab strip's tooltips name their keys through the keymap, so a rebinding shows in them", () => {
    // The strip's + makes a new design, as a browser's or an editor's + does.
    holds(withKeys(TEXT.tabs.add, KEYMAP), key('KeyN', { ctrl: true }));
    expect(withKeys(TEXT.tabs.add, KEYMAP)).not.toContain(key('KeyO', { ctrl: true }));
    holds(withKeys(TEXT.tabs.close, KEYMAP), key('KeyW', { ctrl: true }));
    const km = effectiveKeymap([{ action: 'file.close', context: 'window', chords: [{ code: 'F4' }] }]);
    holds(withKeys(TEXT.tabs.close, km), 'F4');
    expect(withKeys(TEXT.tabs.close, km)).not.toContain(key('KeyW', { ctrl: true }));
    // The two dots' tooltips are words alone, and each tooltip reads differently.
    expect(withKeys(TEXT.tabs.unsaved, KEYMAP)).toBe(TEXT.tabs.unsaved);
    expect(withKeys(TEXT.tabs.waiting, KEYMAP)).toBe(TEXT.tabs.waiting);
    // A tab's tooltip: the path, and the unsaved state on its own line when it has one.
    expect(TEXT.tabs.tabTip('C:\\ships\\Sample.SoH', null)).toBe('C:\\ships\\Sample.SoH');
    holds(TEXT.tabs.tabTip('C:\\ships\\Sample.SoH', TEXT.tabs.unsaved), 'C:\\ships\\Sample.SoH', TEXT.tabs.unsaved);
    const tips = [TEXT.tabs.add, TEXT.tabs.close, TEXT.tabs.closeOther, TEXT.tabs.unsaved, TEXT.tabs.waiting];
    expect(new Set(tips).size).toBe(tips.length);
  });

  it("the sketches' makers carry their arguments, and the Eraser's tip names no key", () => {
    holds(TEXT.sketch.row('sketch-2', TEXT.sketch.onPicture('side.png'), 3), 'sketch-2', 'side.png', 3);
    holds(TEXT.sketch.row('sketch-1', TEXT.sketch.inView, 1), 'sketch-1', TEXT.sketch.inView, 1);
    holds(TEXT.sketch.row('sketch-1', TEXT.sketch.pictureGone('ref-4'), 0), 'sketch-1', TEXT.sketch.pictureGone('ref-4'), 0);
    holds(TEXT.sketch.pictureGone('ref-4'), 'ref-4');
    countsNoun((n) => TEXT.sketch.row('sketch-a', TEXT.sketch.inView, n));
    expect(TEXT.sketch.eraserTip.length).toBeGreaterThan(0);
    expect(TEXT.sketch.eraserTip).not.toMatch(/\b(?:Ctrl|Shift|Alt)\+|\{key:/);
    for (const s of [...allStrings(TEXT.sketch), TEXT.sketch.row('sketch-1', 'in the view', 2)]) {
      expect(s).not.toMatch(/—|\b(silently|actually|really|colour|centre)\b/i);
    }
  });

  it("Add from link's makers: sizes in KB and MB, the total, codes and counts", () => {
    const r = TEXT.reference;
    // Sizes are numbers and units, rounded up to 1 KB.
    holds(r.size(180 * 1024), 180);
    expect(r.size(300)).toBe(r.size(1024));
    holds(r.size(2.4 * 1024 * 1024), '2.4');
    holds(r.total('2.4 MB', 0), '2.4 MB');
    holds(r.total('2.4 MB', 2), '2.4 MB', 2);
    expect(r.total('2.4 MB', 0)).not.toMatch(/\b0\b/); // nothing said about sizes it doesn't know when there are none
    holds(r.serverSaid('https://a.test/x.png', 404), 'https://a.test/x.png', 404);
    holds(r.tooManyLinks(10), 10);
    countsNoun(r.addedCount);
    for (const s of [r.size(5000), r.total('1 KB', 1), r.serverSaid('u', 500), r.tooManyLinks(10), r.addedCount(2)]) {
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
    }
  });

  it("a form's makers carry their arguments and keys, and every choice for a new one has a tip", () => {
    const f = TEXT.model.form;
    holds(f.start.pointsRange(8, 64), 8, 64);
    holds(f.pane.tooClose('0.01 m'), '0.01 m');
    holds(f.did.addSection('2.00 m'), '2.00 m');
    holds(f.view.dragging(3, f.card.width, '2.00 m'), 3, f.card.width, '2.00 m');
    holds(withKeys(f.view.takingTip, KEYMAP), `${key('KeyX')}${TEXT.keys.or}${key('Delete')}`);
    holds(withKeys(f.pane.fitTip, KEYMAP), key('Home'));
    const tips = [f.start.blockTip, f.start.ellipseTip, f.start.roundedBoxTip, ...Object.values(f.start.waysTip), ...Object.values(f.pane.reachTip)];
    for (const tip of tips) expect(tip.length).toBeGreaterThan(0);
    for (const s of [...allStrings(f.pane), ...allStrings(f.did), ...allStrings(f.card), ...allStrings(f.view), ...allStrings(f.start), ...allStrings(f.label)]) expect(s, s).not.toMatch(/—|\b(silently|actually|really)\b/i);
  });
});

describe('whole sentences in the tips', () => {
  english('each tip for a new form, and each reason a key row is fixed, is a sentence', () => {
    const f = TEXT.model.form.start;
    const tips = [f.blockTip, f.ellipseTip, f.roundedBoxTip, ...Object.values(f.waysTip), ...Object.values(TEXT.model.form.pane.reachTip), ...Object.values(TEXT.keys.fixed)];
    for (const tip of tips) expect(tip).toMatch(/^[A-Z].*\.$/);
  });
});

describe("the loft's words", () => {
  it('call each section a cross-section, never a station (a word the game keeps for crew stations)', () => {
    for (const s of [...allStrings(TEXT.loft), ...allStrings(TEXT.model.form)]) expect(s, s).not.toMatch(/station/i);
    for (const b of KEYMAP.filter((k) => k.action === 'tool.loft' || k.action === 'add.menu')) expect(`${shownOf(b)} ${b.what}`).not.toMatch(/station/i);
    // the guide's hull step, which Claude reads
    const hull = api.GUIDE_STEPS.flatMap((g) => [g.title, ...g.checks]).filter((c) => /\bloft/i.test(c));
    expect(hull.length).toBeGreaterThan(0);
    for (const c of hull) expect(c, c).not.toMatch(/\bstations?\b/i);
  });

  it("loop cut's words say a click chooses the loop and Apply cuts it, as it does", () => {
    const loop = [TEXT.toolPanel.hints.loopCut, TEXT.toolPanel.tips.loopCut, KEYMAP.find((k) => k.action === 'tool.loopCut')!.what];
    for (const s of loop) expect(s, s).not.toMatch(/click to cut/i);
    for (const s of [loop[0]!, loop[2]!]) expect(s, s).toContain(TEXT.toolPanel.apply);
  });

  english('the shell and array words say "around", as American English has it', () => {
    const words = [TEXT.toolPanel.tips.shellPart, TEXT.toolPanel.tips.arrayPart, TEXT.toolPanel.hints.arrayPart];
    for (const w of words) {
      expect(w, w).not.toMatch(/\bround (each|an|the)/);
    }
    expect(words.join(' ')).toMatch(/\baround\b/);
  });
});

describe('the Preferences window', () => {
  it('the sections, the editor and the settings rows each have words, in the order the brief names', () => {
    expect(Object.keys(TEXT.prefs.sections)).toEqual(['view', 'input', 'files', 'claude', 'units', 'grid', 'rooms', 'updates']);
    const words = [TEXT.prefs.title, ...Object.values(TEXT.prefs.sections), TEXT.prefs.emulate, TEXT.prefs.capture, TEXT.prefs.reset, TEXT.prefs.resetAll, TEXT.prefs.defaultProject, TEXT.prefs.recentCount, TEXT.menu.preferences, TEXT.actions['app.preferences']];
    for (const w of words) expect(w.length, w).toBeGreaterThan(0);
    expect(new Set(Object.values(TEXT.prefs.sections)).size).toBe(8);
    // The menu item opens a window, so it ends in an ellipsis; the action's label doesn't.
    expect(TEXT.menu.preferences).toMatch(/…$/);
    expect(TEXT.actions['app.preferences']).not.toMatch(/…$/);
    for (const s of allStrings(TEXT.prefs)) expect(s, s).not.toMatch(/—|\b(silently|actually|really|colour|centre|metre)\b/i);
  });

  it("the editor's makers carry their arguments, and each kind of input reads differently", () => {
    holds(TEXT.prefs.alsoBound('Save', 'Window'), 'Save', 'Window');
    holds(TEXT.prefs.takes('Frame All', TEXT.prefs.kinds.key), 'Frame All', TEXT.prefs.kinds.key);
    expect(new Set(Object.values(TEXT.prefs.kinds)).size).toBe(Object.keys(TEXT.prefs.kinds).length);
    holds(TEXT.prefs.plainOnly('Move Tool'), 'Move Tool');
    holds(TEXT.prefs.removeKey('Ctrl+S'), 'Ctrl+S');
    holds(TEXT.prefs.gridRange('Grid size', '0.1 m', '100 m'), 'Grid size', '0.1 m', '100 m');
    holds(TEXT.prefs.notALength('Snap step'), 'Snap step');
    holds(TEXT.prefs.changeKey('Ctrl+S'), 'Ctrl+S');
    holds(TEXT.prefs.resetTip('Save'), 'Save');
    holds(TEXT.prefs.notSaved('the file is locked'), 'the file is locked');
  });
});

describe('F3', () => {
  it("the search's words: Edit › Search…, the action's label, the box's title, hint and empty list", () => {
    expect(TEXT.menu.search).toMatch(/…$/);
    expect(TEXT.actions['search.menu']).not.toMatch(/…$/);
    expect(Object.keys(TEXT.search).sort()).toEqual(['noMatch', 'placeholder', 'title']);
    for (const s of Object.values(TEXT.search)) expect(s.length).toBeGreaterThan(0);
    expect(KEYMAP.find((b) => b.action === 'search.menu')!.what.length).toBeGreaterThan(0);
  });
});

describe('the keys in the words', () => {
  it('each action has a short label, as F3 and the keymap editor list it', () => {
    expect(Object.keys(TEXT.actions).sort()).toEqual([...ACTION_IDS].sort());
    for (const [a, label] of Object.entries(TEXT.actions)) expect(label.length, a).toBeGreaterThan(0);
    expect(new Set(Object.values(TEXT.actions)).size).toBeGreaterThan(ACTION_IDS.length * 0.9);
  });

  english("each action's label is capitalized, with no full stop or ellipsis", () => {
    for (const [a, label] of Object.entries(TEXT.actions)) {
      expect(label, a).toMatch(/^(?:[A-Z]|3D )[^.…]*[^.…\s]$/);
      expect(label, a).not.toMatch(/^[A-Z ]+$/); // no all-caps labels
    }
  });

  it("the Checks jump's lines about hidden, locked and local view parts carry the count, and the key only when one is hidden", () => {
    holds(TEXT.checks.hiddenOrLocked(1, false), 1);
    holds(TEXT.checks.hiddenOrLocked(3, true), 3, '{key:object.showHidden}');
    expect(TEXT.checks.hiddenOrLocked(3, false)).not.toContain('{key:');
    countsNoun((n) => TEXT.checks.hiddenOrLocked(n, false));
    holds(withKeys(TEXT.checks.outsideLocal(2), KEYMAP), 2, key('NumpadDivide'));
  });

  it("Selection to Cursor's note carries how many parts stayed, one or many", () => {
    countsNoun(TEXT.cursor.someStayed);
  });

  it("Add's makers carry their arguments: the undo step names the shape, the kit lines name the file and why", () => {
    holds(TEXT.add.label(TEXT.add.cylinder), TEXT.add.cylinder);
    expect(TEXT.add.label(TEXT.add.box)).not.toBe(TEXT.add.label(TEXT.add.torus));
    holds(TEXT.add.kitTooBig('Kit.SoH'), 'Kit.SoH', '64');
    holds(TEXT.add.kitUnreadable('Kit.SoH', 'The disk is gone.'), 'Kit.SoH', 'The disk is gone.');
    holds(TEXT.add.kitNotDesign('Kit.SoH', 'Not a design.'), 'Kit.SoH', 'Not a design.');
    holds(TEXT.add.noPieces('Kit.SoH'), 'Kit.SoH');
    // Each shape's action label, panel title and undo step read the same name.
    for (const k of ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus'] as const) expect(TEXT.actions[`add.${k}`]).toBe(TEXT.add[k]);
    expect(TEXT.actions['add.kitPiece']).toBe(TEXT.add.kitPiece);
  });

  it("the Door menu's makers carry the part's label, and a side's carries its room's name and the void's id", () => {
    for (const f of [TEXT.door.notLeaf, TEXT.door.linked, TEXT.door.symmetry, TEXT.door.doorAmong]) holds(f('Mesh #3 (Hatch)'), 'Mesh #3 (Hatch)');
    expect(new Set([TEXT.door.notLeaf('P'), TEXT.door.linked('P'), TEXT.door.symmetry('P'), TEXT.door.doorAmong('P')]).size).toBe(4);
    holds(TEXT.door.sideLabel('Bridge', 12), 'Bridge', 12);
    holds(TEXT.door.voidLabel(12), 12);
    holds(TEXT.door.sizeTip);
    // The menu item reads as the action, the panel's title as the undo step.
    expect(TEXT.keymap['door.make'].way).toBe(`${TEXT.menu.movingParts} › ${TEXT.menu.headDoor} › ${TEXT.actions['door.make']}`);
    expect(TEXT.door.makeTitle).toBe(TEXT.door.makeStep);
    for (const s of [TEXT.door.hull, ...Object.values(TEXT.door.sizes)]) expect(s).not.toMatch(/—/);
  });

  it("the door rows' state names: Closed, Open 10 % to Open 90 %, Open, the stuck and locked four, each its own, and Play Door's menu way", () => {
    for (let k = 1; k <= 9; k++) holds(TEXT.door.stateName(k), `${k * 10}`);
    expect(new Set(Array.from({ length: 15 }, (_, k) => TEXT.door.stateName(k))).size).toBe(15);
    expect(TEXT.keymap['door.play'].way).toBe(`${TEXT.menu.movingParts} › ${TEXT.menu.headDoor} › ${TEXT.actions['door.play']}`);
    // The marks' legend names the three states a shut door's box lets a player through in, as the slider names them.
    holds(TEXT.door.marksLegend, TEXT.door.stateName(10), TEXT.door.stateName(12), TEXT.door.stateName(14));
    for (const s of [TEXT.door.emptyState, TEXT.door.noStates, TEXT.door.storedLine, TEXT.door.playNeedsDoor, TEXT.door.stateTip, TEXT.door.playTip, TEXT.door.marksLegend]) expect(s).not.toMatch(/—/);
  });

  it("the Stored row's words and the landing gear rows: gear states named for what the ship does, each line filled in", () => {
    for (let k = 1; k <= 9; k++) holds(TEXT.gear.stateName(k), k);
    expect(new Set(Array.from({ length: 13 }, (_, k) => TEXT.gear.stateName(k))).size).toBe(13);
    holds(TEXT.door.finalizedAs(TEXT.door.stateName(0)), TEXT.door.stateName(0));
    holds(TEXT.gear.finalizedAs(TEXT.gear.stateName(0)), TEXT.gear.stateName(0));
    // The stored lines point at the Stored row.
    holds(TEXT.door.storedLine, TEXT.door.stored);
    holds(TEXT.gear.storedLine, TEXT.door.stored);
    expect(TEXT.door.storeStep).not.toBe(TEXT.gear.storeStep);
    const lines = [
      TEXT.door.stored, TEXT.door.storedTip, TEXT.door.storeStep, TEXT.door.storedLine,
      TEXT.gear.group, TEXT.gear.stateTip, TEXT.gear.emptyState, TEXT.gear.noStates, TEXT.gear.playTip, TEXT.gear.stopTip,
      TEXT.gear.storedLine, TEXT.gear.storedTip, TEXT.gear.storeStep,
    ];
    for (const s of lines) {
      expect(s.length).toBeGreaterThan(0);
      expect(s).not.toMatch(/—/);
    }
  });

  it("Edit Motion's words: the menu item ends in … and the action's label doesn't, F1 names the menu item, and each line is filled in", () => {
    expect(TEXT.menu.editMotion).toBe(`${TEXT.actions['door.editMotion']}…`);
    expect(TEXT.keymap['door.editMotion'].way).toBe(`${TEXT.menu.movingParts} › ${TEXT.menu.headDoor} › ${TEXT.menu.editMotion}`);
    for (const s of [TEXT.door.editTitle, TEXT.door.editStep, TEXT.door.editNeedsDoor, TEXT.door.editMotionTip, TEXT.door.keepsStates, TEXT.keymap['door.editMotion'].what]) {
      expect(s.length).toBeGreaterThan(0);
      expect(s).not.toMatch(/—/);
    }
    // The step reads differently from Make Door's, and the reason differs from Play Door's.
    expect(TEXT.door.editStep).not.toBe(TEXT.door.makeStep);
    expect(TEXT.door.editNeedsDoor).not.toBe(TEXT.door.playNeedsDoor);
  });

  it("Import's makers carry their arguments: the size, the report's figures and the file's name", () => {
    holds(TEXT.importer.tooBig(70 * 1024 * 1024), '70', '64');
    holds(TEXT.importer.notModel('Hull.fbx'), 'Hull.fbx');
    holds(TEXT.importer.unreadable('Hull.obj', 'The disk is gone.'), 'Hull.obj', 'The disk is gone.');
    holds(TEXT.importer.size('1.5', '20', '0.25', 'm'), '1.5', '20', '0.25', 'm');
    holds(TEXT.importer.report(12000, 3, 11), '12,000', 3, 11);
    countsNoun((n) => TEXT.importer.report(12, n, 0));
    holds(TEXT.importer.bytes(1_234_567), '1.2');
    holds(TEXT.importer.memory('1.2 MB', '20.1 MB'), '1.2 MB', '20.1 MB');
    expect(TEXT.importer.report(1, 1, 0)).not.toBe(TEXT.importer.report(2, 1, 0));
    for (const k of ['keep', 'outward', 'file'] as const) expect(TEXT.importer.orient[k]).toBeTruthy();
  });

  it("Export's makers carry their arguments: the part count, the file's name and why a write failed", () => {
    holds(TEXT.exporter.holds(1200), '1,200');
    countsNoun(TEXT.exporter.holds);
    holds(TEXT.exporter.saved('Hull.glb'), 'Hull.glb');
    holds(TEXT.exporter.exists('Hull.obj'), 'Hull.obj');
    holds(TEXT.exporter.failed('Hull.glb', 'The disk is full.'), 'Hull.glb', 'The disk is full.');
    expect(TEXT.actions['file.export']).toBe(TEXT.menu.export.replace('…', ''));
    for (const f of ['obj', 'glb'] as const) {
      expect(TEXT.exporter.formats[f]).toBeTruthy();
      expect(TEXT.dialogs.exportFilters[f]).toBeTruthy();
    }
  });

  it("Save View as Image's makers carry the file's name, and its words are filled in", () => {
    holds(TEXT.viewImage.saved('Marram.png'), 'Marram.png');
    holds(TEXT.viewImage.exists('Marram.png'), 'Marram.png');
    for (const s of [TEXT.viewImage.cantDraw, TEXT.viewImage.notEncoded, TEXT.viewImage.notSaved, TEXT.viewImage.notPng, TEXT.dialogs.imageTitle]) expect(s.length).toBeGreaterThan(0);
    expect(TEXT.dialogs.imageFilter.length).toBeGreaterThan(0);
    expect(TEXT.actions['view.saveImage']).toBe(TEXT.menu.saveImage.replace('…', ''));
  });

  it("Copy and Paste's makers carry their arguments: the count, the design's name and core's notes", () => {
    countsNoun(TEXT.clip.copied);
    countsNoun((n) => TEXT.clip.pasted(n, 'Ship'));
    holds(TEXT.clip.pasted(2, 'Hauler.SoH'), 'Hauler.SoH');
    holds(TEXT.clip.pastedWith(1, 'Hauler.SoH', 'ties to parts not copied were cleared'), 'Hauler.SoH', 'ties to parts not copied were cleared');
    expect(TEXT.clip.step(1).length).toBeGreaterThan(0);
    holds(TEXT.clip.step(3), 3);
    expect(TEXT.actions['object.copy']).toBe(TEXT.menu.copy);
    expect(TEXT.actions['object.paste']).toBe(TEXT.menu.paste);
    for (const s of [TEXT.clip.empty, TEXT.clip.tooBig]) expect(s.length).toBeGreaterThan(0);
    holds(TEXT.clip.tooBig, '64');
    holds(TEXT.clip.nothingPasted('the design\'s part 2 is hidden or locked'), 'hidden or locked');
    // Copy's line names the menu way through the menu's own words.
    holds(TEXT.clip.copied(2), `${TEXT.menu.edit} › ${TEXT.menu.paste}`);
  });

  it("the prop library's question names the project and the file", () => {
    holds(TEXT.props.createAsk('Marram'), 'Marram');
    expect(TEXT.props.create.length).toBeGreaterThan(0);
  });

  it("the prop library's refusals name the file and keep the system's words", () => {
    holds(TEXT.props.createExists('Props.SoH'), 'Props.SoH');
    holds(TEXT.props.createFailed('Props.SoH', 'The disk is full.'), 'Props.SoH', 'The disk is full.');
    holds(TEXT.props.otherDrive('Moved.SoH'), 'Moved.SoH');
    holds(TEXT.props.tooBig('Props.SoH'), 'Props.SoH', '64');
  });

  it('a library ref Save As could not rebase is named, without promising how its props show', () => {
    holds(TEXT.props.notRebased('../Props.SoH'), '../Props.SoH');
    expect(TEXT.props.notRebased('../Props.SoH')).not.toMatch(/show as missing/);
  });

  it('a library clip pasted plain says why; one pasted linked from a folder the design cannot read names the ref', () => {
    expect(TEXT.props.plainNoFolder.length).toBeGreaterThan(0);
    holds(TEXT.props.plainOtherDrive('Props.SoH'), 'Props.SoH');
    holds(TEXT.props.pastedOutside('../project/Props.SoH'), '../project/Props.SoH');
    holds(TEXT.props.plainUnread('Props.SoH', 'its "library" has no id'), 'Props.SoH', 'its "library" has no id');
  });

  it('a library copy pasted plain names the cut prop; a linked paste from an unsaved library and a paste into the library say so', () => {
    holds(TEXT.clip.notWholeProps('Table'), '"Table"');
    expect(TEXT.clip.notWholeProps(null).length).toBeGreaterThan(0);
    expect(TEXT.clip.notWholeProps(null)).not.toContain('null');
    expect(TEXT.clip.noPropsCopied.length).toBeGreaterThan(0);
    for (const s of [TEXT.clip.libraryUnsaved, TEXT.clip.plainInLibrary]) expect(s.length).toBeGreaterThan(0);
    expect(TEXT.actions['object.pastePlain']).toBe(TEXT.menu.pastePlain);
    expect(TEXT.keymap['object.pastePlain'].way).toBe(`${TEXT.menu.edit} › ${TEXT.menu.pastePlain}`);
  });

  it('Duplicate Linked on placed props names the prop copied whole, and refuses a mix with other parts', () => {
    holds(TEXT.props.duplicatedWhole('Table'), '"Table"');
    holds(TEXT.props.mixedDuplicate, TEXT.menu.objectDuplicateLinked);
  });

  it("a library's companion that isn't a plain file is said apart from one that is a link", () => {
    expect(TEXT.props.companionNotFile.length).toBeGreaterThan(0);
    expect(TEXT.props.companionLink.length).toBeGreaterThan(0);
    expect(TEXT.props.companionLink).not.toBe(TEXT.props.companionNotFile);
  });

  it("each LibraryRead reason has its own words, and those naming the ref carry it", () => {
    for (const make of [TEXT.props.why.missing, TEXT.props.why.outside, TEXT.props.why.notLibrary]) holds(make('../Props.SoH'), '../Props.SoH');
    holds(TEXT.props.why.unreadable('../Props.SoH', 'its "library" has no id'), '../Props.SoH', 'its "library" has no id');
    const reasons = [TEXT.props.why.noProject, TEXT.props.why.none, ...[TEXT.props.why.missing, TEXT.props.why.outside, TEXT.props.why.notLibrary].map((m) => m('x.SoH'))];
    expect(new Set(reasons).size).toBe(reasons.length);
  });

  it('Make Prop starts its panel at "Prop N", with N given', () => {
    holds(TEXT.props.defaultName(3), 3);
    expect(TEXT.props.defaultName(1)).not.toBe(TEXT.props.defaultName(2));
  });

  it("Make Prop's refusal for a part of a prop names the part and the prop, and points at Update Prop", () => {
    holds(TEXT.props.inProp('Mesh #4 (Leg)', 'Table'), 'Mesh #4 (Leg)', '"Table"', `${TEXT.menu.object} › ${TEXT.menu.prop} › ${TEXT.actions['prop.update']}`);
  });

  it("Dissolve Prop's refusal for a part outside the prop names the part and the prop", () => {
    holds(TEXT.props.notAllInProp('Hull #9', 'Table'), 'Hull #9', '"Table"');
  });

  it("Dissolve Prop's line names the prop", () => {
    holds(TEXT.props.dissolved('Table'), '"Table"');
  });

  it("Add › Prop's refusal of a prop names it and carries core's reason, without a doubled period", () => {
    holds(TEXT.props.cantPlace('Table', 'there is no part 4 in the library.'), '"Table"', 'there is no part 4 in the library');
    expect(TEXT.props.cantPlace('Table', 'gone.')).not.toContain('..');
  });

  it("the prop libraries' words: Update Props, the save reminder, another library, several to relocate (prop library plan, Task 13)", () => {
    for (const t of [TEXT.props.saveToKeep, TEXT.props.reloadCurrent, TEXT.props.relocateNotLibrary, TEXT.props.reloadNeedsPlaced, TEXT.props.nothingToRelocate]) expect(t.length).toBeGreaterThan(0);
    expect(TEXT.props.updateWaits.length).toBeGreaterThan(0);
  });

  it("a library ref leading to another library names the ref and the way to Relocate (prop library plan, Task 13)", () => {
    holds(TEXT.props.otherLibrary('../Props.SoH'), '../Props.SoH', `${TEXT.menu.file} › ${TEXT.menu.propLibrary} › ${TEXT.actions['library.relocate']}`);
    expect(TEXT.props.otherLibrary('x.SoH')).not.toBe(TEXT.props.why.notLibrary('x.SoH'));
  });

  it('Relocate with several libraries not found names each and the first it picks for (prop library plan, Task 13)', () => {
    holds(TEXT.props.relocateSeveral(['Props.SoH', '../Old/Props.SoH']), '2', 'Props.SoH', '../Old/Props.SoH');
    expect(TEXT.props.relocateSeveral(['A.SoH', 'B.SoH'])).toMatch(/A\.SoH.*B\.SoH.*A\.SoH/s); // the list, then the first again
  });

  it("Add › Prop's other-drive reason names the library file, and the next step after Create points at Make Prop", () => {
    holds(TEXT.props.why.otherDrive('Props.SoH'), 'Props.SoH');
    expect(TEXT.props.why.otherDrive('Props.SoH')).not.toBe(TEXT.props.why.outside('Props.SoH'));
    holds(TEXT.props.createdNext, `${TEXT.menu.object} › ${TEXT.menu.prop} › ${TEXT.actions['prop.make']}`);
  });

  it("Add › Prop's words: its label, its undo steps as core names them, and reasons pointing at the menu ways", () => {
    expect(TEXT.actions['add.prop']).toBe(TEXT.add.prop);
    holds(TEXT.props.noPlaceable, `${TEXT.menu.object} › ${TEXT.menu.prop} › ${TEXT.actions['prop.make']}`);
    holds(TEXT.props.noProject, TEXT.menu.file);
    const said = [TEXT.props.noNesting, TEXT.props.noProject, TEXT.props.noPlaceable, TEXT.props.why.noProject, TEXT.props.openNoProject];
    expect(new Set(said).size).toBe(said.length);
    const rows = [TEXT.props.prop, TEXT.props.link, TEXT.props.room, TEXT.props.front, TEXT.props.back, TEXT.props.keepLibrary, TEXT.props.linked, TEXT.props.appended];
    expect(new Set(rows).size).toBe(rows.length);
  });

  it("Object › Prop's and File › Prop Library's reasons point at the menu ways by their own words", () => {
    holds(TEXT.props.notLibrary, `${TEXT.menu.file} › ${TEXT.menu.propLibrary} › ${TEXT.actions['library.open']}`);
    holds(TEXT.props.noProp, TEXT.actions['prop.make']);
    const said = [TEXT.props.notLibrary, TEXT.props.noProp, TEXT.props.twoProps, TEXT.props.openNoProject];
    expect(new Set(said).size).toBe(said.length);
  });

  it("Make Local's and Revert Overrides' labels, F1 ways and reasons (prop library plan, Task 12)", () => {
    for (const a of ['prop.makeLocal', 'prop.revert'] as const) expect(TEXT.keymap[a].way).toBe(`${TEXT.menu.object} › ${TEXT.menu.prop} › ${TEXT.actions[a]}`);
    holds(TEXT.props.needsPlaced, `${TEXT.menu.add} › ${TEXT.actions['add.prop']}`);
    holds(TEXT.props.selectWholeToRevert, TEXT.actions['prop.revert']);
    const said = [TEXT.props.needsPlaced, TEXT.props.noOverrides, TEXT.props.selectWholeToRevert, TEXT.props.mixedDuplicate, TEXT.menu.needsParts];
    expect(new Set(said).size).toBe(said.length);
  });

  english("file names and their endings stand in the words as they are", () => {
    holds(TEXT.props.createAsk('Marram'), 'Props.SoH');
    holds(TEXT.props.saveToKeep, '.SoH');
    for (const f of ['obj', 'glb'] as const) holds(TEXT.dialogs.exportFilters[f], `.${f}`);
    holds(TEXT.dialogs.imageFilter, '.png');
  });

  it("the prop library's words follow the word rules", () => {
    for (const s of allStrings(TEXT.props)) {
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
      expect(s).not.toMatch(/colour|behaviour|centre/i);
    }
  });

  it("Join's and Separate's makers carry their arguments: the part's label, the count and core's notes", () => {
    for (const make of [TEXT.join.notHullOrMesh, TEXT.join.linked, TEXT.join.symmetry]) holds(make('Door #4 (Aft)'), 'Door #4 (Aft)');
    expect(new Set([TEXT.join.notHullOrMesh('X'), TEXT.join.linked('X'), TEXT.join.symmetry('X')]).size).toBe(3);
    holds(TEXT.join.joined(3), 3);
    holds(TEXT.join.joinedWith(2, 'the joined faces now block walking'), 2, 'the joined faces now block walking');
    countsNoun(TEXT.separate.made);
    countsNoun((n) => TEXT.separate.madeWith(n, 'a note'));
    holds(TEXT.separate.madeWith(2, 'check the hull volume.'), 'check the hull volume');
    expect(TEXT.separate.madeWith(2, 'check the hull volume.')).not.toContain('..');
    holds(TEXT.separate.none('part 1 is one piece, so there is nothing to separate'), 'part 1 is one piece');
    for (const t of [TEXT.join.needsTwo, TEXT.join.needsActive, TEXT.separate.title, TEXT.separate.selection, TEXT.separate.loose]) expect(t.length).toBeGreaterThan(0);
    expect(TEXT.menu.meshSeparate.endsWith('…')).toBe(true);
  });

  it("Extrude's makers carry the count; the fin line names Shell by its tool name", () => {
    countsNoun(TEXT.extrude.made);
    countsNoun(TEXT.extrude.madeFin);
    holds(TEXT.extrude.madeFin(1), TEXT.hullTools.shellPart);
    expect(TEXT.extrude.madeFin(2)).not.toBe(TEXT.extrude.made(2));
    expect(TEXT.extrude.noEdge.length).toBeGreaterThan(0);
    // The menu entry starts a move, so no "…".
    expect(TEXT.menu.meshExtrude.endsWith('…')).toBe(false);
  });

  it("Select More and Less: the menu entries read as the actions' labels, with no …", () => {
    expect(TEXT.menu.selectMore).toBe(TEXT.actions['select.more']);
    expect(TEXT.menu.selectLess).toBe(TEXT.actions['select.less']);
    for (const t of [TEXT.menu.selectMore, TEXT.menu.selectLess]) expect(t.endsWith('…')).toBe(false);
  });

  it("Repeat Last's words: the other-mode line carries the action's name; the menu item has no …", () => {
    holds(TEXT.repeat.otherMode(TEXT.actions['mesh.hide']), TEXT.actions['mesh.hide']);
    for (const t of [TEXT.repeat.nothing, TEXT.repeat.cantMove, TEXT.repeat.partsOnly]) expect(t.length).toBeGreaterThan(0);
    expect(TEXT.actions['repeat.last']).not.toContain('…');
    expect(TEXT.menu.repeatLast).toBe(TEXT.actions['repeat.last']);
  });

  it("Undo History's words: Claude's steps carry their label; the menu item ends in … and the action's label doesn't", () => {
    holds(TEXT.history.byClaude('Lift the fin'), 'Lift the fin');
    for (const t of [TEXT.history.title, TEXT.history.original, TEXT.history.empty, TEXT.history.busy, TEXT.history.outOfDate, TEXT.history.stopped, TEXT.history.lost]) expect(t.length).toBeGreaterThan(0);
    expect(TEXT.actions['history.list']).not.toContain('…');
    expect(TEXT.menu.undoHistory).toBe(`${TEXT.actions['history.list']}…`);
  });

  it("the Pivot button's words carry the choice's name", () => {
    holds(TEXT.pivot.button(TEXT.pivot.individual), TEXT.pivot.individual);
    expect(TEXT.pivot.button(TEXT.pivot.median)).not.toBe(TEXT.pivot.button(TEXT.pivot.cursor));
  });

  it('a running move\'s status line with a note carries both', () => {
    holds(TEXT.transform.withNote('Scale: 2.00', TEXT.pivot.noActive), 'Scale: 2.00', TEXT.pivot.noActive);
  });

  it("the Orientation button's words carry the choice's name", () => {
    holds(TEXT.orientation.button(TEXT.orientation.local), TEXT.orientation.local);
    expect(TEXT.orientation.button(TEXT.orientation.global)).not.toBe(TEXT.orientation.button(TEXT.orientation.normal));
  });

  it("an orientation working as Global names the orientation chosen", () => {
    holds(TEXT.orientation.asGlobal(TEXT.orientation.normal), TEXT.orientation.normal);
    expect(TEXT.orientation.asGlobal(TEXT.orientation.local)).not.toBe(TEXT.orientation.asGlobal(TEXT.orientation.normal));
  });

  it('the Orientation tooltip with a note carries both', () => {
    holds(TEXT.orientation.tipWith(TEXT.orientation.tip, TEXT.orientation.activeOnly), TEXT.orientation.tip, TEXT.orientation.activeOnly);
  });

  it("the floor view's lines carry the floor's name, and the top and lowest floor read differently", () => {
    holds(TEXT.cut.floor('Engineering'), 'Engineering');
    holds(TEXT.cut.top);
    holds(TEXT.cut.bottom);
    expect(TEXT.cut.top).not.toBe(TEXT.cut.bottom);
    // The status bar's note of what is cut.
    holds(TEXT.cut.shows.floor('Engineering'), 'Engineering');
    holds(TEXT.cut.shows.height('1.50 m'), '1.50 m');
    holds(TEXT.cut.shows.withBox(TEXT.cut.shows.floor('the floor of Hold')), TEXT.cut.shows.floor('the floor of Hold'));
    holds(TEXT.cut.shows.box);
    // Standing or walking: the note says the cut is raised, and keeps the cut set.
    holds(TEXT.cut.shows.raised(TEXT.cut.shows.floor('the floor of Hold')), TEXT.cut.shows.floor('the floor of Hold'));
    expect(TEXT.cut.shows.raised(TEXT.cut.shows.floor('the floor of Hold'))).not.toBe(TEXT.cut.shows.floor('the floor of Hold'));
    // The cuts' words, with their keys through the keymap.
    for (const s of [TEXT.cut.floorOff, TEXT.cut.noFloors, TEXT.cut.floorGone, TEXT.cut.heightOff, TEXT.cut.boxOff, TEXT.cut.stripLabel, TEXT.cut.stripTip]) holds(s);
    expect(withKeys(TEXT.cut.boxOn, KEYMAP)).toContain(chordText({ code: 'KeyB', alt: true }));
    expect(withKeys(TEXT.cut.boxPrompt, KEYMAP)).toContain(chordText({ code: 'Escape' }));
  });

  it("Stand here's and the walk's words name their keys through the keymap, and Preferences has the camera rows", () => {
    for (const t of [TEXT.camera.notFloor, TEXT.camera.nothingThere, TEXT.menu.standHere, TEXT.menu.walk, TEXT.keys.mouse.double, TEXT.keys.context.walk, TEXT.prefs.contexts.walk, TEXT.prefs.zoomToMouse, TEXT.prefs.zoomToMouseNote, TEXT.prefs.eyeHeight, TEXT.prefs.eyeHeightNote]) holds(t);
    expect(withKeys(TEXT.camera.standPrompt, KEYMAP)).toContain(chordText({ code: 'Escape' }));
    const walking = withKeys(TEXT.camera.walking, KEYMAP);
    for (const k of ['Enter', 'Escape']) expect(walking).toContain(chordText({ code: k }));
    for (const t of [walking, withKeys(TEXT.keymap['view.walk'].what, KEYMAP)]) {
      for (const k of ['{keyList:walk.keep}', '{keyList:walk.cancel}']) expect(t).toContain(withKeys(k, KEYMAP));
    }
    // A key list of three, and of one.
    const three = effectiveKeymap([{ action: 'walk.keep', context: 'walk', chords: [{ code: 'Enter' }, { code: 'Space' }, { code: 'KeyK' }] }]);
    expect(withKeys('{keyList:walk.keep} or a left click', three)).toBe(`${[TEXT.keys.named.enter, TEXT.keys.named.space, 'K'].join(TEXT.keys.listComma)} or a left click`);
    expect(withKeys('{keyList:walk.cancel} or a right click', KEYMAP)).toBe(`${TEXT.keys.named.esc} or a right click`);
    for (const k of ['W', 'A', 'S', 'D', 'E', 'Q', TEXT.keys.shift]) expect(walking).toContain(k);
    expect(withKeys(TEXT.camera.standPrompt, effectiveKeymap([{ action: 'tool.cancel', context: 'window', chords: [{ code: 'KeyQ' }] }]))).toContain('Q');
    // A rebound walk key shows in the walk's line and its F1 words.
    const arrows = effectiveKeymap([{ action: 'walk.forward', context: 'walk', chords: [{ code: 'ArrowUp' }] }]);
    for (const t of [TEXT.camera.walking, TEXT.keymap['view.walk'].what]) expect(withKeys(t, arrows)).toContain(`${TEXT.keys.named.up}${TEXT.keys.listComma}`);
  });

  english("the walk's lines read their keys as a list with one \"or\"", () => {
    for (const t of [withKeys(TEXT.camera.walking, KEYMAP), withKeys(TEXT.keymap['view.walk'].what, KEYMAP)]) expect(t).not.toMatch(/ or [^.;]* or a (?:left|right) click/);
  });

  it("the view's notes on own pictures, sketches and themed faces, and the icon parts switch", () => {
    for (const t of [TEXT.view.ownPicturesMissing, TEXT.prefs.iconPartsGame, TEXT.prefs.iconPartsNote, TEXT.view.themedFaces]) holds(t);
    // Read from TEXT, not pinned: the owner edits the wording in text.ts.
    expect(TEXT.view.themedFaces).toEqual(expect.any(String));
    for (const why of ['refused', 'missing', 'tooLarge', 'unreadable'] as const) {
      const t = TEXT.view.sketchNotShown('~/plans/deck.png', why);
      holds(t);
      expect(t).toContain('~/plans/deck.png');
    }
  });

  it("a status line's two notes carry both", () => {
    holds(TEXT.transform.bothNotes(TEXT.pivot.noActive, TEXT.orientation.activeOnly), TEXT.pivot.noActive, TEXT.orientation.activeOnly);
  });

  it("an axis in a turned frame carries its letter and the orientation's name", () => {
    holds(TEXT.transform.frameAxis('Z', TEXT.orientation.normal), 'Z', TEXT.orientation.normal);
    expect(TEXT.transform.frameAxis('X', TEXT.orientation.local)).not.toBe(TEXT.transform.frameAxis('Y', TEXT.orientation.local));
  });

  it("chord text's words carry the key", () => {
    holds(TEXT.keys.numpad('1'), '1');
    holds(TEXT.keys.numpad('/'), '/');
    expect(TEXT.keys.none.length).toBeGreaterThan(0);
    expect(Object.keys(TEXT.keys.context)).toEqual(['object', 'edit', 'loft', 'toolMenu', 'walk', 'preview', 'helm', 'command', 'navigation', 'engineer', 'fireControl', 'power', 'sensors', 'shields', 'surgery', 'transporter', 'uv', 'knife']);
    for (const s of Object.values(TEXT.keys.context)) expect(s).toMatch(/^ \S/); // each follows a chord after a space
  });

  it('every {key:…} and {drag:…} in TEXT and in the keymap names an action with a key, so withKeys always has one to put in', () => {
    // A job's tip is given its action's id, so it is asked with real ones; the sample argument is no action.
    const tips = (['job.first', 'job.second', 'job.third'] as const).map((a) => TEXT.frame.jobTip('Layout', a));
    const all = [...allStrings(TEXT).filter((t) => !t.includes('{key:Sample.SoH}')), ...tips, ...KEYMAP.map((b) => b.what), ...KEYMAP.flatMap((b) => (b.way === undefined ? [] : [b.way]))];
    const named = all.flatMap((t) => [...t.matchAll(/\{(?:key|drag|keyList):([^}]*)\}/g)].map((m) => m[1]!));
    expect(named.length).toBeGreaterThan(5);
    expect(all.some((t) => t.includes('{drag:'))).toBe(true);
    // Some words are for the Modern keys of Preview alone, and name a key only that set has.
    for (const a of named) expect([...KEYMAP, ...keymapOf('modern')].some((b) => b.action === a && b.chords.length > 0), a).toBe(true);
    for (const t of all) expect(withKeys(t, KEYMAP), t).not.toMatch(/\{(?:key|drag|keyList):/);
  });

  it('the mouse words name the default buttons through the keymap: the right-click row, the loft rows, the measure and scale tips', () => {
    for (const a of ['nav.orbit', 'nav.pan'] as const) holds(withKeys(TEXT.menu.contextRow.what, KEYMAP), keysText(KEYMAP.find((b) => b.action === a)!));
    holds(withKeys(KEYMAP.find((b) => b.action === 'loft.drag')!.way ?? '', KEYMAP), chordText({ code: 'Mouse0', gesture: 'drag' }));
    holds(withKeys(TEXT.measure.tip, KEYMAP), key('Escape'));
    holds(withKeys(TEXT.reference.scalePrompt, KEYMAP), key('Escape'));
    const q = effectiveKeymap([{ action: 'tool.cancel', context: 'window', chords: [{ code: 'KeyQ' }] }]);
    expect(withKeys(TEXT.reference.scalePrompt, q)).not.toContain(key('Escape'));
    expect(TEXT.keys.mouse.buttons).toHaveLength(5);
    for (const w of [TEXT.keys.mouse.click, TEXT.keys.mouse.drag, TEXT.keys.mouse.wheelUp, TEXT.keys.mouse.wheelDown]) expect(w.length).toBeGreaterThan(0);
    for (const r of Object.values(TEXT.keys.fixed)) expect(r.length).toBeGreaterThan(0);
  });

  it('the strings that name a key name it through the keymap: a rebound key shows in them', () => {
    holds(withKeys(TEXT.model.editNeedsOne, KEYMAP), key('Tab'));
    holds(withKeys(TEXT.page.keysClose, KEYMAP), 'F1');
    holds(withKeys(TEXT.loft.tip, KEYMAP), key('KeyA', { shift: true }));
    holds(withKeys(TEXT.toolPanel.pickRefused.noEdit('faces'), KEYMAP), key('Tab'), 'faces');
    for (const t of [TEXT.model.editNeedsOne, TEXT.model.objectModeTip, TEXT.model.editModeTip, TEXT.toolPanel.pickRefused.noEdit('edges')]) {
      expect(t, t).not.toMatch(/\bTab\b/);
    }
    // The select-mode keys (review I1): the header's tooltips and the grayed reasons.
    const modeKeys = [TEXT.model.pointsTip, TEXT.model.edgesTip, TEXT.model.facesTip].map((t) => withKeys(t, KEYMAP));
    modeKeys.forEach((t, i) => holds(t, i + 1));
    holds(withKeys(TEXT.edit.similarNeedsFaces, KEYMAP), '3');
    holds(withKeys(TEXT.edit.firstLastNeedPoints, KEYMAP), '1');
    const moved = effectiveKeymap([{ action: 'select.faces', context: 'edit', chords: [{ code: 'KeyF' }] }]);
    for (const t of [TEXT.edit.similarNeedsFaces, TEXT.model.facesTip]) {
      holds(withKeys(t, moved), 'F');
      expect(withKeys(t, moved)).not.toContain('3');
    }
    for (const t of [TEXT.model.pointsTip, TEXT.model.edgesTip, TEXT.model.facesTip, TEXT.edit.similarNeedsFaces, TEXT.edit.firstLastNeedPoints]) expect(t, t).not.toMatch(/\([0-9]\)/);
  });

  it("an action the registry refuses says why: a cross-section's with no form begun", () => {
    expect(TEXT.loft.notOpen.length).toBeGreaterThan(0);
    expect(TEXT.loft.notOpen).not.toMatch(/—|\b(silently|actually|really)\b/i);
  });

  it("the Outliner's words carry the filter's text, and its outside-local-view line names the key", () => {
    holds(TEXT.outliner.noMatch('bri'), 'bri');
    holds(withKeys(TEXT.outliner.cantSelectOutside, KEYMAP), key('NumpadDivide'));
    for (const s of [TEXT.outliner.noMatch('hull 2'), ...allStrings(TEXT.outliner)]) expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
  });

  it("a placed part's marks name its prop, and the status line adds the library's standing", () => {
    holds(TEXT.outliner.prop.linked('Table'), 'Table');
    holds(TEXT.outliner.prop.member('Table'), 'Table');
    holds(TEXT.placedStatus.after('Leg (Mesh #3)', 'Table', TEXT.placedStatus.outOfDate), 'Leg (Mesh #3)', 'Table', TEXT.placedStatus.outOfDate);
    // Each standing has its own words, and an unreadable library is never said as a missing one.
    const standings = ['current', 'outOfDate', 'missing', 'otherLibrary', 'notInLibrary', 'outside', 'unreadable', 'noProject'] as const;
    expect(new Set(standings.map((s) => TEXT.placedStatus[s])).size).toBe(standings.length);
    expect(TEXT.outliner.prop.unreadable).not.toBe(TEXT.outliner.prop.missing);
    // The marks' screen reader names are short; the long lines are tooltips.
    for (const n of [TEXT.outliner.prop.linkName, TEXT.outliner.prop.overrideName, TEXT.outliner.prop.warnName]) expect(n.length).toBeLessThan(25);
    for (const s of allStrings(TEXT.placedStatus).concat(allStrings(TEXT.outliner.prop))) expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
  });

  it("the Surface workspace's texture words carry their file names and numbers, in American spelling", () => {
    holds(TEXT.surface.notPng('photo.jpg'), 'photo.jpg');
    holds(TEXT.surface.notStored('plates.png', 'The disk is full.'), 'plates.png', 'The disk is full.');
    holds(TEXT.surface.notCopied('textures/sign.png', 'It is gone.'), 'textures/sign.png', 'It is gone.');
    holds(TEXT.surface.renamedOnCopy('textures/sign.png', 'textures/sign 2.png'), 'textures/sign.png', 'textures/sign 2.png');
    holds(TEXT.surface.import.colorError('24'), '24');
    holds(TEXT.surface.import.memory('980,000', '0.8%'), '980,000', '0.8%');
    holds(TEXT.surface.import.compressed('41,200'), '41,200');
    holds(TEXT.surface.import.downscaled('3000 × 1500', '2048 × 1024'), '3000 × 1500', '2048 × 1024');
    holds(TEXT.surface.import.suggestFull('131,072', '19'), '131,072', '19');
    expect(TEXT.surface.needsFolder.length).toBeGreaterThan(0);
    // The three depths and the two kinds each have their own words.
    expect(new Set(Object.values(TEXT.surface.import.depthNames)).size).toBe(3);
    expect(TEXT.surface.import.kindNames.surface).not.toBe(TEXT.surface.import.kindNames.picture);
    for (const s of allStrings(TEXT.surface)) {
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
      expect(s).not.toMatch(/colour|grey|metre/i);
    }
  });

  it("the Surface tab's palette words carry their numbers and names, and each choice has its own words", () => {
    const t = TEXT.surface;
    holds(t.place.own(9), 9);
    holds(t.place.sheet(10), 10);
    expect(t.place.own(9)).not.toBe(t.place.sheet(9));
    countsNoun(t.faces);
    holds(t.cost('4\u2009096'), '4\u2009096');
    holds(t.slotSize(512, 256, t.depthWords.indexed), 512, 256, t.depthWords.indexed);
    holds(t.slotLabel(4), 4);
    holds(t.confirm.move(4, 9), 4, 9);
    holds(t.confirm.merge(4, 9), 4, 9);
    holds(t.confirm.free(4), 4);
    holds(t.confirm.freeInto(4, 9, 12), 4, 9, 12);
    holds(t.drop.oneState('Open 30 %'), 'Open 30 %');
    holds(t.dropNotImage('Floor'), 'Floor');
    holds(t.dropFirstOnly('a.png', 3), 'a.png', 3);
    expect(new Set([t.drop.everyState, t.drop.oneState(null), t.drop.noFace]).size).toBe(3);
    holds(t.steps.apply('Plates'), 'Plates');
    holds(t.steps.add('Plates'), 'Plates');
    holds(t.steps.move(4, 9), 4, 9);
    holds(t.steps.merge(4, 9), 4, 9);
    holds(t.steps.free(4), 4);
    holds(t.steps.rename('Plates'), 'Plates');
    holds(t.steps.replace('Slot 4'), 'Slot 4');
    holds(t.gameTerms(4, t.gameMaterial), 4, t.gameMaterial);
    holds(t.gameImage('sign.png'), 'sign.png');
    holds(t.gameLibrary('Plate Metal Box', 70), 'Plate Metal Box', 70);
    holds(t.meters.memory('41'), '41');
    holds(t.meters.compressed('90'), '90');
    holds(t.meters.memoryTip('49', '120'), '49', '120');
    holds(t.meters.compressedTip('9', '14'), '9', '14');
    holds(t.meters.slots(7), 7);
    holds(t.packPlan.sheet(10, 3), 10, 3);
    holds(t.packPlan.reduction('Sign, Plate', 6), 'Sign, Plate', 6);
    holds(t.packPlan.apart('Display', 'it would show'), 'Display', 'it would show');
    holds(t.packPlan.freed('4, 6'), '4, 6');
    holds(t.import.colors('300', '256'), '300', '256');
    holds(t.import.size(64, 32), 64, 32);
    holds(t.import.cantRead('sign.jpg'), 'sign.jpg');
    holds(t.renameLabel('Plates'), 'Plates');
    holds(TEXT.status.palette(7, '41', '65'), 7, '41', '65');
    expect(TEXT.surface.applyTip.length).toBeGreaterThan(0);
    // Each slot word, menu entry and depth word is its own.
    expect(new Set(Object.values(t.holds)).size).toBe(Object.keys(t.holds).length);
    expect(new Set(Object.values(t.slotMenu)).size).toBe(Object.keys(t.slotMenu).length);
    expect(new Set(Object.values(t.depthWords)).size).toBe(3);
    expect(new Set([t.add.library, t.add.file, t.add.clipboard]).size).toBe(3);
    // The Low/High effect switch is Drydock's own choice (Task 4's ruling): nothing here words it as the game's.
    for (const s of allStrings(TEXT.surface)) expect(s).not.toMatch(/odd second/i);
  });

  it("the UV editor's words (Surface B Task 4)", () => {
    const u = TEXT.surface.uv;
    holds(u.figures('20.0 px per foot', '0.15', '25.0% unused', '4 096'), '20.0 px per foot', '0.15', '25.0% unused', '4 096');
    holds(u.density('20.0'), '20.0');
    holds(u.waste('25.0'), '25.0');
    holds(u.move('0.25', '0'), '0.25', '0');
    holds(u.rotate('90'), '90');
    holds(u.scale('1', '2'), '1', '2');
    holds(u.typed('0.25'), '0.25');
    holds(u.unsavedKept('textures/a-relaid-1.png', 'The disk is full.'), 'textures/a-relaid-1.png', 'The disk is full.');
    holds(u.steps.effect('Shields'), 'Shields');
    holds(u.steps.unwrapBy('By Facing'), 'By Facing');
    expect(new Set(Object.values(u.unwrap.items)).size).toBe(Object.keys(u.unwrap.items).length);
    countsNoun(u.picked);
    countsNoun(u.otherPartsLeft);
    // Each layer, mode and menu entry its own words; the button's tip names its key from the keymap.
    expect(new Set(Object.values(u.layers)).size).toBe(2);
    expect(new Set(Object.values(u.modes)).size).toBe(3);
    expect(new Set(Object.values(u.menus)).size).toBe(Object.keys(u.menus).length);
    expect(new Set(Object.values(u.steps).filter((x) => typeof x === 'string')).size).toBe(Object.values(u.steps).filter((x) => typeof x === 'string').length);
    expect(u.buttonTip).toContain('{key:uv.editor}');
    expect(u.modeTip).toContain('{key:uv.modeCorners}');
    expect(TEXT.surface.meters.compressedQuick.length).toBeGreaterThan(0);
    for (const x of [...allStrings(u), TEXT.surface.meters.compressedQuick]) {
      expect(x).not.toMatch(/—|\b(silently|actually|really)\b/i);
      expect(x).not.toMatch(/colour|grey|metre/i);
    }
  });

  it("the finish panel's, the header's and the eyedropper's words (Surface A Task 6)", () => {
    const t = TEXT.surface;
    expect(t.mixed.length).toBeGreaterThan(0);
    countsNoun(t.finish.picked);
    countsNoun(t.selectBy.picked);
    holds(t.finish.station('Fire control', 12), 'Fire control', 12);
    holds(t.finish.index(7), 7);
    holds(t.finish.noStations(t.finish.stationNames.weapon), t.finish.stationNames.weapon);
    holds(t.finish.steps.texture('Plates'), 'Plates');
    holds(t.finish.steps.tie(t.systems.maneuver), t.systems.maneuver);
    holds(t.finish.steps.look(t.looks.lamp!), t.looks.lamp!);
    holds(t.selectBy.texture('Plates'), 'Plates');
    holds(t.selectBy.slot(4), 4);
    holds(t.selectBy.paint('#C8A040'), '#C8A040');
    holds(t.selectBy.effect(t.systems.shield), t.systems.shield);
    holds(t.selectBy.look(t.looks.glass!), t.looks.glass!);
    holds(t.eyedropper.read('Plates'), 'Plates');
    // A system and a look for each of core's, each its own words; six themes; four effect states.
    expect(new Set(Object.values(t.systems)).size).toBe(10);
    expect(Object.keys(t.looks).sort()).toEqual(Object.keys(api.LOOKS).sort());
    expect(new Set(Object.values(t.looks)).size).toBe(Object.keys(api.LOOKS).length);
    expect(t.finish.themes).toHaveLength(6);
    expect(new Set(Object.values(t.header.states)).size).toBe(4);
    expect(t.header.play).not.toBe(t.header.pause);
    expect(t.header.stateTip.length).toBeGreaterThan(0);
    expect(t.header.levelTip).toContain('{key:mode.toggle}');
    expect(TEXT.menu.animateEffects.length).toBeGreaterThan(0);
    expect(TEXT.actions['view.animateEffects']).toBe(TEXT.menu.animateEffects);
    for (const s of allStrings(TEXT.surface)) {
      expect(s).not.toMatch(/—|\b(silently|actually|really)\b/i);
      expect(s).not.toMatch(/colour|grey|metre/i);
    }
  });
});

describe('text of the module row, the Crew section and the piece choice (Systems S2 Task 3)', () => {
  const holdsAll = (s: string, ...parts: string[]): void => {
    for (const p of parts) expect(s, `${s} lacks ${p}`).toContain(p);
  };

  it('the makers carry the names they are given, and no line asks for berths or beds', () => {
    const p = TEXT.systems.partModule;
    holdsAll(p.notCounted('Shield Station 4'), 'Shield Station 4');
    holdsAll(p.label('Kinetic Shield Module', 1), 'Kinetic Shield Module');
    holdsAll(p.label('Kinetic Shield Module', 3), 'Kinetic Shield Module', '3');
    expect(p.many(3)).toContain('3');
    const c = TEXT.systems.crew;
    holdsAll(c.fliesMissing(['helm'], 'a Helm Station'), 'helm', 'a Helm Station');
    holdsAll(c.officerNone(1, 0), '1', '0');
    holdsAll(c.transporter(4, '10,000'), '4', '10,000');
    holdsAll(c.rowRoom('Bridge'), 'Bridge');
    holdsAll(c.doorLine(3, '2 Hull'), '3', '2 Hull');
    holdsAll(TEXT.systems.previewStarts('No helm.'), 'No helm.');
    holdsAll(TEXT.systems.previewClears('No helm.'), 'No helm.');
    holdsAll(TEXT.transform.onPiece('Move', 'gun'), 'Move', 'gun');
    // The owner's rule: berths are spawn points, so nothing tells the user to add berths or beds.
    const mine = allStrings([TEXT.systems.partModule, TEXT.systems.crew, TEXT.item.piece, TEXT.systems.previewStarts, TEXT.systems.previewClears]);
    for (const s of mine) expect(s, s).not.toMatch(/\b(add|more|extra|another|build|place)\b[^.]{0,30}\b(berths?|beds?|bunks?)\b/i);
  });

  english('a missing station is named as one list, and an officer is optional, never a fault', () => {
    const c = TEXT.systems.crew;
    expect(c.fliesMissing(['helm'], 'x')).toContain('no helm station.');
    expect(c.fliesMissing(['navigator', 'helm'], 'x')).toContain('no navigator or helm station.');
    expect(c.fliesMissing(['navigator', 'helm', 'engineer'], 'x')).toContain('no navigator, helm or engineer station.');
    expect(c.officerNone(0, 0)).toMatch(/optional/);
  });

  it('every piece the Piece row offers has a name and a tip', () => {
    for (const k of ['whole', 'base', 'gun', 'screen', 'gunner'] as const) {
      expect(TEXT.item.piece[k].length).toBeGreaterThan(0);
      expect(TEXT.item.piece.pieceTip[k].length).toBeGreaterThan(0);
    }
    for (const k of ['base', 'gun', 'screen', 'gunner'] as const) expect(TEXT.transform.pieces[k].length).toBeGreaterThan(0);
  });

  it('the Add menu names the tick, and its action has a label and words in F1', () => {
    expect(TEXT.actions['add.asMesh']).toBe(TEXT.add.asMesh);
    expect(TEXT.keymap['add.asMesh'].what.length).toBeGreaterThan(0);
  });
});

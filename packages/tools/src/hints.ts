// SPDX-License-Identifier: MIT
// What an answer adds at the moment a feature would help: one line saying what to call and what it gives, each kind once
// a session and only while the feature hasn't been used in it; and on a refusal, the way that works, each time. The
// lines about joins are join-words.ts', said each time. A condition reads what the call was given, what it answered and
// the ship before and after its step: nothing is rendered or checked for a hint, and a hint never costs an answer.
import { drawingOf, hullVolume, measureDesign, type Companion, type Design } from '@drydock-soh/core/api';
import { scriptName, toolName } from './names';
import type { Session } from './session';
import type { ToolDef, ToolResult } from './tool';

type Input = Readonly<Record<string, unknown>>;

interface Memory {
  /** The tools and options called in this session. */
  readonly used: Set<string>;
  /** The kinds of hint given. */
  readonly told: Set<string>;
  /** The lines of the last long script. */
  script: ReadonlySet<string> | null;
}

const memories = new WeakMap<Session, Memory>();
function memoryOf(s: Session): Memory {
  let m = memories.get(s);
  if (!m) memories.set(s, (m = { used: new Set(), told: new Set(), script: null }));
  return m;
}

const obj = (v: unknown): Input => (v !== null && typeof v === 'object' && !Array.isArray(v) ? (v as Input) : {});
const list = (v: unknown): readonly unknown[] => (Array.isArray(v) ? v : []);

/** apply_edits' edits, each under the name it is listed by. */
const editsOf = (input: Input): { op: string; args: readonly unknown[] }[] =>
  list(input.edits).map((e) => ({ op: typeof obj(e).op === 'string' ? scriptName(obj(e).op as string) : '', args: list(obj(e).args) }));

/** Edits and tools that put a part on both sides of the ship or keep it there. */
const BOTH_SIDES = ['keep_on_both_sides', 'keep_symmetric', 'copy_to_other_side', 'edit_with_symmetry', 'keepOnBothSides', 'keepSymmetric', 'copyToOtherSide', 'editWithSymmetry'];

/** The features a call used: its tool, and those that are a field or an edit of it. */
function featuresOf(name: string, input: Input): string[] {
  const out = [name];
  const add = (cond: unknown, feature: string): void => void (cond ? out.push(feature) : 0);
  if (BOTH_SIDES.includes(name)) out.push('keep_on_both_sides');
  if (name === 'render_view') {
    add(input.section, 'see_section');
    add(input.join, 'see_join');
    add(input.before_after, 'see_before_after');
    add(input.look === 'form', 'form');
  }
  if (name === 'add_section_loft' || name === 'replace_loft' || name === 'see_loft_sections') {
    add(input.preview === true, 'see_loft_sections');
    add(obj(input.opts).replace !== undefined, 'replace_loft');
    add(obj(input.spec).round, 'round');
  }
  if (name === 'add_loft_by_corners' || name === 'edit_loft') add(obj(input.opts).bothSides, 'keep_on_both_sides');
  if (name === 'read_reference') add(input.beside, 'see_beside_reference');
  if (name === 'measure') add(input.apart, 'measure_between_parts');
  if (name === 'cut_part') add(obj(input.opts).mode === 'union', 'unite_parts');
  if (name === 'run_script') add(input.file !== undefined || input.values !== undefined, 'script_file');
  if (name === 'hull_volume') add(input.by_part, 'by_part');
  if (name === 'apply_edits') {
    for (const { op, args } of editsOf(input)) {
      add(op === 'changeOrRemoveCut', 'change_or_remove_cut');
      add(BOTH_SIDES.includes(op), 'keep_on_both_sides');
      add(op === 'addSectionLoft' && obj(args[1]).replace !== undefined, 'replace_loft');
      add(op === 'cutPart' && obj(args[2]).mode === 'union', 'unite_parts');
    }
  }
  return out;
}

/** The line of kind `key`: the ways not used yet, or none when it was given or every way has been used. */
function hint(m: Memory, key: string, ...ways: (readonly [feature: string, words: string])[]): string[] {
  if (m.told.has(key)) return [];
  const left = ways.filter(([feature]) => !m.used.has(feature));
  if (!left.length) return [];
  m.told.add(key);
  return [`Also: ${left.map(([, words]) => words).join('; ')}.`];
}

/** Whether the line of kind `key` can still be given, so that its condition is worth working out. */
const open = (m: Memory, key: string, ...features: string[]): boolean => !m.told.has(key) && features.some((f) => !m.used.has(f));

type Box = { readonly min: readonly number[]; readonly max: readonly number[] };
const boxOf = (d: Design, part: number): Box | null => measureDesign(d, { part }).part?.box ?? null;
const middle = (b: Box, k: number): number => (b.min[k]! + b.max[k]!) / 2;
const isLoft = (c: Companion, part: number): boolean => drawingOf(c, part)?.drawing.kind === 'form';

/** Each of the two boxes holds the other's middle. */
const alike = (a: Box, b: Box): boolean =>
  [0, 1, 2].every((k) => middle(a, k) >= b.min[k]! && middle(a, k) <= b.max[k]! && middle(b, k) >= a.min[k]! && middle(b, k) <= a.max[k]!);

/** `b` is `a` seen in the ship's middle plane, x = 0, to 0.05 ft. */
const mirrored = (a: Box, b: Box): boolean =>
  [0, 1, 2].every((k) => {
    const [min, max] = k === 0 ? [-a.max[0]!, -a.min[0]!] : [a.min[k]!, a.max[k]!];
    return Math.abs(b.min[k]! - min) <= 0.05 && Math.abs(b.max[k]! - max) <= 0.05;
  });

/** At most this many new parts are compared with the others, in a design of at most this many parts. */
const MOST_NEW = 4, MOST_PARTS = 400;

/** What the step of this call, from `before` to the design now, gives rise to. */
function afterStep(s: Session, m: Memory, name: string, before: { design: Design; companion: Companion }): string[] {
  const doc = s.doc;
  if (!doc || name === 'undo' || name === 'redo') return [];
  const now = s.pairNow(doc);
  if (now.design === before.design) return [];
  const out: string[] = [];

  if (open(m, 'volume', 'by_part')) {
    const [was, is] = [hullVolume(before.design), hullVolume(now.design)];
    if (was !== null && is !== null && was > 0 && Math.abs(is - was) > was * 0.02) {
      out.push(...hint(m, 'volume', ['by_part', `the hull volume went from ${Math.round(was)} to ${Math.round(is)} m3; hull_volume with by_part: true shows each hull part's share`]));
    }
  }

  const replace = open(m, 'replace', 'replace_loft');
  const mirror = open(m, 'mirror', 'keep_on_both_sides');
  if (!replace && !mirror) return out;
  const was = new Set(before.design.parts.map((p) => p.id));
  const is = now.design.parts.map((p) => p.id);
  // A deleted part's id is given again, so the deletions of apply_edits and of a script are read from their edits too.
  const deleted = new Set<unknown>(s.lastEdits.filter((x) => scriptName(x.op) === 'deletePart').map((x) => (x as { args: readonly unknown[] }).args[0]));
  const added = is.filter((id) => !was.has(id) || deleted.has(id));
  if (!added.length || added.length > MOST_NEW) return out;

  if (replace) {
    const left = new Set(is);
    const gone = [...was].filter((id) => (!left.has(id) || deleted.has(id)) && isLoft(before.companion, id)).slice(0, MOST_NEW);
    const again = gone.length > 0 && added.some((id) => {
      if (!isLoft(now.companion, id)) return false;
      const b = boxOf(now.design, id);
      return b !== null && gone.some((old) => {
        const a = boxOf(before.design, old);
        return a !== null && alike(a, b);
      });
    });
    if (again) out.push(...hint(m, 'replace', ['replace_loft', 'replace_loft changes a loft in place and keeps its name, its twin, its smoothing and its cuts']));
  }

  if (mirror && is.length <= MOST_PARTS) {
    const linked = (a: number, b: number): boolean => Object.values(now.companion.links).some((g) => [a, b].every((id) => g.parts.some((p) => p.id === id)));
    let boxes: (readonly [number, Box | null])[] | null = null;
    const byHand = added.some((id) => {
      const a = boxOf(now.design, id);
      // A part over the middle is its own other side.
      if (a === null || (a.min[0]! < 0 && a.max[0]! > 0)) return false;
      boxes ??= is.map((other) => [other, boxOf(now.design, other)] as const);
      return boxes.some(([other, b]) => other !== id && b !== null && mirrored(a, b) && !linked(id, other));
    });
    if (byHand) out.push(...hint(m, 'mirror', ['keep_on_both_sides', 'keep_on_both_sides keeps a part and its mirror image linked, so that a change to one is made to both']));
  }
  return out;
}

/** A script at least this long, sent again with at least this share of its lines unchanged. */
const LONG_SCRIPT = 1000, SAME_SHARE = 0.8;

function scriptAgain(m: Memory, code: string): string[] {
  if (code.length < LONG_SCRIPT) return [];
  const lines = new Set(code.split('\n').map((l) => l.trim()).filter((l) => l !== ''));
  const last = m.script;
  m.script = lines;
  if (!last || [...lines].filter((l) => last.has(l)).length < SAME_SHARE * Math.max(lines.size, last.size)) return [];
  return hint(m, 'script', ['script_file', 'run_script takes file, a script kept in the project folder, and values, what changes from run to run, so it needn\'t be sent again']);
}

/** A view from under the ship: the bottom view, or a camera looking up. */
function fromBelow(input: Input): boolean {
  if (input.view === 'bottom' || list(input.views).includes('bottom')) return true;
  const camera = obj(input.camera);
  const eye = list(camera.eye) as number[], target = list(camera.target) as number[];
  if (eye.length !== 3 || target.length !== 3) return false;
  const d = [0, 1, 2].map((k) => eye[k]! - target[k]!);
  return d[2]! < -0.35 * Math.hypot(...d);
}

/** A fit's score from which the outline reads as right. */
const GOOD_SCORE = 0.9;

/** What the call itself gives rise to: its input and its answer. */
function ofCall(m: Memory, name: string, input: Input, r: ToolResult): string[] {
  const out: string[] = [];
  const told = r.warnings ?? [];
  // The core's words for a cut that stops short (cut_told.rs).
  if (told.some((w) => /^(Stops |Goes through in part)/.test(w))) {
    out.push(...hint(m, 'cut', ['see_section', 'see_section shows how deep the cut goes and what is left behind it'], ['change_or_remove_cut', 'change_or_remove_cut deepens, moves or takes out a cut the part keeps']));
  }
  // The core's words for a point that jumps (loft_jumps.rs).
  if (told.some((w) => / moves .* sideways between sections /.test(w))) {
    out.push(...hint(m, 'loft', ['see_loft_sections', 'see_loft_sections draws every section with its points numbered, to find the one that jumps']));
  }
  if (name === 'compare_with_reference') {
    const score = /Mean silhouette score: (\d+(?:\.\d+)?)/.exec(r.text)?.[1];
    if (score !== undefined && Number(score) >= GOOD_SCORE) {
      out.push(...hint(m, 'inside', ['see_beside_reference', 'only the outline was compared; see_beside_reference shows the drawing beside the ship, to compare what is inside it']));
    }
  }
  if (name === 'render_view' && input.look !== 'form' && !input.section && !input.join && fromBelow(input)) {
    out.push(...hint(m, 'below', ['form', "render_view with look: 'form' shows the shape of an underside, which the other looks leave dark"]));
  }
  if (name === 'read_reference' && !input.beside && input.mark === undefined) {
    out.push(...hint(m, 'measure', ['measure_reference', 'measure_reference reads sizes and edges off this picture to the pixel']));
  }
  if (name === 'run_script' && typeof input.code === 'string') out.push(...scriptAgain(m, input.code));
  return out;
}

/** The refusals, by their words, that have a way that works, and the way. */
const WAYS: readonly (readonly [refusal: RegExp, way: string])[] = [
  [/cutter doesn't reach the target/, 'see_section shows where the cutter and the part are.'],
  [/pocket breaks through|hole stops inside/, 'see_section shows how deep the part is there.'],
  [/parts( \d+ and \d+)? don't meet/, 'measure_between_parts gives the gap between them and where it is narrowest.'],
  [/lies wholly inside part \d+, so there is no join/, 'see_section shows one inside the other.'],
  [/there is no reference plane .* the design has none/, 'add_or_change_reference with file adds one.'],
];

/** What a refused call's message is followed by. */
function ofRefusal(s: Session, m: Memory, name: string, input: Input, message: string): string[] {
  const out = WAYS.filter(([refusal]) => refusal.test(message)).map(([, way]) => way);
  const design = s.doc;
  if (design && (name === 'bevel_edges' || name === 'fillet_parts') && open(m, 'round', 'round')) {
    const companion = s.pairNow(design).companion;
    if ([input.id, input.a, input.b].some((id) => typeof id === 'number' && isLoft(companion, id))) {
      out.push(...hint(m, 'round', ['round', "a loft's end is rounded without a bevel: replace_loft with round: { end: 2 } in its spec"]));
    }
  }
  if ((name === 'add_section_loft' || name === 'replace_loft') && input.preview !== true) {
    out.push(...hint(m, 'loft', ['see_loft_sections', 'see_loft_sections draws every section with its points numbered, and makes nothing']));
  }
  return out;
}

/** `t` with the hints after its answers and the ways after its refusals. */
export function hinting(t: ToolDef): ToolDef {
  return {
    ...t,
    async handler(s, given) {
      const input = obj(given);
      const name = toolName(t.name);
      const m = memoryOf(s);
      const step = s.lastChange;
      s.lastEdits = [];
      let r: ToolResult;
      try {
        r = await t.handler(s, given);
      } catch (e) {
        for (const f of featuresOf(name, input)) m.used.add(f);
        if (e instanceof Error) {
          try {
            const ways = ofRefusal(s, m, name, input, e.message);
            if (ways.length) e.message = [e.message, ...ways].join('\n');
          } catch {
            // The refusal stands as it is.
          }
        }
        throw e;
      }
      for (const f of featuresOf(name, input)) m.used.add(f);
      const lines: string[] = [];
      try {
        lines.push(...ofCall(m, name, input, r));
        if (s.lastChange && s.lastChange !== step) lines.push(...afterStep(s, m, name, s.lastChange.before));
      } catch {
        // The answer stands without them.
      }
      return lines.length ? { ...r, text: [r.text, ...lines].join('\n') } : r;
    },
  };
}

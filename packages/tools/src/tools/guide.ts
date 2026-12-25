// SPDX-License-Identifier: MIT
// get_guide: serves the guided session's steps from the core. The steps and their wording are the core's
// (knowledge/guide); this file only picks what was asked for and lays it out for the model to read: the index of every
// step when no id is given, one step whole by its id.
import { GUIDE_STEPS, guideStepsDone, type GuideStep } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';

const NL = '\n';

/** What the index says before its steps: how the guide is read. */
export const GUIDE_INDEX_HEAD =
  'The guide for building a ship, step by step. This is its index. Take the steps in order, and open each one when you get to it: get_guide { "id": "..." } gives the whole step. ' +
  'A step you have not opened is not done by its line here.';

function bullets(head: string, items: readonly string[]): string[] {
  return items.length ? [head, ...items.map((c) => `- ${c}`)] : [];
}

/** One step whole: what it does, its page, then its checks and what to show. Its tools are named in the page. */
function layOut(step: GuideStep, n: number): string {
  return [`${n}. ${step.title} [${step.id}]`, step.does, '', step.page.trim(), '', ...bullets('Done when:', step.checks), ...bullets('Show the user:', step.show)].join(NL).trimEnd();
}

/** What the user's guide panel holds: the step it has open and the steps the user ticked for this ship. */
interface Panel {
  readonly open: string | undefined;
  readonly done: ReadonlySet<string>;
}

/** Null without a window: the stand-alone server has no panel. */
function panelOf(s: Session): Panel | null {
  if (!s.view) return null;
  return { open: s.view.guideStep, done: s.doc ? guideStepsDone(s.doc.companion as never) : new Set() };
}

/** The index: each step's number, title and id, and its one or two lines; with a panel, what it has open and ticked. */
function index(panel: Panel | null): string {
  const at = panel?.open === undefined ? -1 : GUIDE_STEPS.findIndex((s) => s.id === panel.open);
  const said = [
    ...(at < 0 ? [] : [`The user's guide panel is on step ${at + 1} [${GUIDE_STEPS[at]!.id}].`]),
    ...(panel && GUIDE_STEPS.some((s) => panel.done.has(s.id)) ? ['The user has ticked the steps marked [done].'] : []),
  ];
  const line = (s: GuideStep, i: number): string => `${i + 1}. ${s.title} [${s.id}]${panel?.done.has(s.id) ? ' [done]' : ''}${NL}   ${s.summary}`;
  return [GUIDE_INDEX_HEAD, ...said, '', ...GUIDE_STEPS.map(line)].join(NL);
}

const FIELDS = {
  id: { type: 'string', description: `one step's id (${GUIDE_STEPS.map((s) => s.id).join(', ')}); left out, the index is returned: every step's id with a line or two on it` },
} as const;

const getGuideTool: ToolDef = {
  name: 'get_guide',
  description:
    'The guide for building a ship step by step, from the references to the test in the game, and for giving a ship or an object its surface. Without an id it gives the index: each step in a line or two. ' +
    'With an id it gives that step whole: what it does, how it is done and with which tools, the checks that confirm it and what to show the user. Open a step when you get to it. Changes nothing.',
  inputSchema: objectSchema(FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { id } = readInput('get_guide', FIELDS, input);
    if (id === undefined) return { text: index(panelOf(s)) };
    const at = GUIDE_STEPS.findIndex((step) => step.id === id);
    if (at < 0) throw new ToolRefused(`get_guide: there is no step "${id}"; the steps are ${GUIDE_STEPS.map((s) => s.id).join(', ')}`);
    return { text: layOut(GUIDE_STEPS[at]!, at + 1) };
  },
};

export const guideTools: readonly ToolDef[] = Object.freeze([getGuideTool]);

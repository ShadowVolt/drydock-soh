// SPDX-License-Identifier: MIT
// The document worker's answers to the Interior tab (shared/interior-protocol.ts): one function a question, in a file for
// each area. An answer is worked out from the document as it stands, plain data the page can be sent; it never changes the
// document. What it refuses in core's words, the page shows.
import * as api from '@drydock-soh/core/api';
import { questions, type DragFigures, type RustDocument } from '@drydock-soh/core-rs';
import type { InteriorAsk, InteriorAsks, InteriorKind, PreviewFigures, PreviewWant } from '../../shared/interior-protocol';
import { trialEdits, type Trial } from '../trial-edits';
import { jointAnswers } from './joints';
import { keyOf } from './kept';
import { lightAnswers } from './light';
import { lookAnswers } from './look';
import { peopleAnswers } from './people';
import { operatorAnswers, operatorNow } from './operator';
import { placingAnswers } from './placing';
import { floorOutside, roomAnswers } from './rooms';
import { spaceAnswers } from './space';

/** What an answer is worked out from. */
export interface InteriorOn {
  readonly design: api.Design;
  readonly companion: api.Companion;
  /** The document's handle, for `questions`, which answer in columns. */
  readonly handle: RustDocument['handle'];
  /** The file held under a token (DocumentHost.holdImport): a ship to try in a bay. Undefined when it is gone. */
  held(token: number): Uint8Array | undefined;
}
/** The answers of the questions `K`, as each file gives its own. */
export type AnswersOf<K extends InteriorKind> = { readonly [Q in K]: (on: InteriorOn, ask: InteriorAsk<Q>) => InteriorAsks[Q]['answer'] };

const ANSWERS: AnswersOf<InteriorKind> = { ...roomAnswers, ...placingAnswers, ...jointAnswers, ...spaceAnswers, ...peopleAnswers, ...operatorAnswers, ...lookAnswers, ...lightAnswers };

/** The answer to `ask`; throws core's refusal. */
export function interiorFound(on: InteriorOn, ask: InteriorAsk): InteriorAsks[InteriorKind]['answer'] {
  if (!Object.hasOwn(ANSWERS, ask.kind)) throw new Error(`the interior has no question "${String(ask.kind)}"`);
  return (ANSWERS[ask.kind] as (on: InteriorOn, ask: InteriorAsk) => InteriorAsks[InteriorKind]['answer'])(on, ask);
}

/** How dragged rooms sit now. A found one is measured from how it stands once taken over, which the preview's edits begin with. */
function dragOf(doc: RustDocument, t: Trial, rooms: readonly api.RoomRef[]): PreviewFigures['drag'] {
  const shown = { design: t.design, companion: t.companion };
  const told = (f: DragFigures): DragFigures => ({ ...f, placed: f.placed.map((p) => floorOutside(p, t.companion.rooms?.rooms[p.room])) });
  if (rooms.every((r) => keyOf(doc, r) !== null)) return told(questions.dragFigures(doc.handle, shown as never, rooms));
  const list = api.roomList(doc.design, doc.companion);
  const adopt = rooms.flatMap((r) => (keyOf(doc, r) !== null ? [] : list.filter((x) => typeof r === 'number' && x.key === null && x.parts.includes(r)).map((x) => api.adoptRoom(x.parts))));
  return told(trialEdits(doc, adopt, (start) => questions.dragFigures({ design: start.design, companion: start.companion } as never, shown as never, rooms.map((r) => keyOf(start, r) ?? r))));
}

/** The walked parts that a trial makes or changes, in triangles: nobody sees them, so they have no picture of their own. */
function walkedOf(doc: RustDocument, t: Trial): readonly Float32Array[] {
  return t.design.parts.filter((p) => p.type === api.PART_TYPES.RoomVoid && api.getPart(doc.design, p.id) !== api.getPart(t.design, p.id)).flatMap(({ id }) => {
    const shell = questions.topology({ design: t.design, companion: t.companion }, id);
    return shell?.triangles.length ? [Float32Array.from({ length: 3 * shell.triangles.length }, (_, i) => shell.points[3 * shell.triangles[Math.floor(i / 3)]! + (i % 3)]!)] : [];
  });
}

/** The figures beside a preview, from the document and the trial it was drawn from: called while the trial lives. */
export function previewFigures(doc: RustDocument, t: Trial, want: PreviewWant): PreviewFigures {
  return {
    ...(want.rooms?.length ? { drag: dragOf(doc, t, want.rooms) } : {}),
    ...(want.load ? { load: api.gameLoad(t.design, t.companion, want.load) } : {}),
    ...(want.operator !== undefined ? { operator: operatorNow(t, want.operator) } : {}),
    ...(want.walked ? { walked: walkedOf(doc, t) } : {}),
  };
}

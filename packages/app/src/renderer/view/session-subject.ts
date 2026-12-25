// SPDX-License-Identifier: MIT
// What G, R, S and the handles work on when no part is picked: a reference picture, or the rooms picked in Interior (interior/hands/rooms-session.ts). The view asks here alone, and
// knows nothing of either: it runs the session and hands each its matrix. Interior says what it has with setSubjectSource while its session stands.
import type * as api from '@drydock-soh/core/api';
import type { TransformMode } from './transform';
import type { Frame } from './orientation';

/** A thing that is moved, turned or resized as a whole and is no part. A matrix is in the ship, from where the thing was when the session began. */
export interface SessionSubject {
  /** What a turn and a resize go about, and where the handles stand. */
  readonly pivot: api.Vec3;
  /** Its own axes, for the header's Local. */
  readonly frame: api.Mat4;
  /** It resizes evenly only. */
  readonly even?: boolean;
  /** Its turns catch by themselves: the angle that `deg` about the unit `axis` comes to (TransformStart.turns). */
  turns?(deg: number, axis: api.Vec3, ctrl: boolean): number;
  /** Draws it moved; null: where it is. Called for each frame of a drag. */
  preview(m: api.Mat4 | null): void;
  /** Makes one step of it. Never rejects: a refusal is said, and the answer is false. The preview is taken away afterward. */
  commit(m: api.Mat4): Promise<boolean>;
}
export interface SubjectAsk {
  readonly tool: TransformMode;
  /** Shift+D and Alt+D: it is copies that move, and the thing stays. */
  readonly copies: 'none' | 'own' | 'linked';
}
/** Who has a subject. Asked only while no part is picked. */
export interface SubjectSource {
  /** Where its handles stand now, null for none. Asked at every draw, so it is kept, not worked out. */
  spot(tool: TransformMode): { readonly pivot: api.Vec3; readonly frame: api.Mat4 } | null;
  /** A session begins: what it works on; a reason why it can't; null when nothing is picked. */
  begin(ask: SubjectAsk): SessionSubject | { readonly refused: string } | null;
  /** Tab: the part that edit mode opens on for it; a reason why there is none; null when nothing is picked, or it has no answer. */
  shape(): { readonly part: number } | { readonly refused: string } | null;
}

let source: SubjectSource | null = null;
export function setSubjectSource(s: SubjectSource | null): void {
  source = s;
}
export const subjectSource = (): SubjectSource | null => source;

/** The axes of a matrix, as the view's orientations have them. */
export const axesOf = (m: api.Mat4): Frame => [0, 1, 2].map((c): api.Vec3 => [m[c]!, m[4 + c]!, m[8 + c]!]) as unknown as Frame;

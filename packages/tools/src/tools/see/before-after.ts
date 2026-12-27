// SPDX-License-Identifier: MIT
// render_view's `before_after`: the ship before the last change beside the ship now, from one camera at one scale.
import type { CustomView, RenderOptions, ViewName } from '@drydock-soh/core/api';
import type { Session } from '../../session';
import { ToolRefused, type ToolResult } from '../../tool';

/**
 * Both drawn with `opts` from `view`, and put side by side (questions.sideBySide). A named view fits itself to what it draws, so it is made a camera without perspective here that holds both.
 * The last change is Session.lastChange; refused when there is none since the design was opened. The parts it added or changed are named, and highlighted when `opts` highlights nothing.
 */
export async function beforeAfter(s: Session, opts: RenderOptions, view: ViewName | CustomView): Promise<ToolResult> {
  void [s, opts, view];
  throw new ToolRefused('render_view: not built yet: before and after');
}

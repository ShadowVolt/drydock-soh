// SPDX-License-Identifier: MIT
// The Firing Point tool: the next click on the ship is where the station of ToolWith.part fires from. It goes with the part
// clicked. Esc keeps the old point.
import { TEXT } from '../../shared/text';
import { surfaceHit } from '../view/landing';
import { rowOf } from '../view/part-rows';
import type { InteriorDeps } from './deps';
import { setFiringPoint } from './things/firing-row';
import type { InteriorTool } from './tools';

export function firingTool(d: InteriorDeps): InteriorTool {
  const station = d.state.toolWith.part ?? null;
  return {
    panel: null,
    prompt: () => TEXT.interior.firing.prompt,
    click(px) {
      if (station === null) return false;
      const { view } = d.ctx;
      const hit = surfaceHit(view.scene, view.viewport.ray(px), view.shown.snapSkip());
      if (!hit) {
        d.ctx.status(TEXT.interior.firing.nowhere);
        return true;
      }
      d.state.openTool(null);
      void setFiringPoint(d, station, { at: hit.point, ...('part' in hit ? { part: hit.part } : {}) });
      return true;
    },
    update(what) {
      if (what.has('design') && (station === null || rowOf(d.host().design, station) === null)) d.state.openTool(null);
    },
    dispose: () => undefined,
  };
}

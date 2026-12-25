// SPDX-License-Identifier: MIT
// The line over the workspace when joined faces came apart, as they do where another program changed a part's shape: what
// happened, Join Flat Faces for those parts, and Close. It asks nothing that has to be answered and blocks nothing.
import { TEXT } from '../shared/text';
import type { DocumentSession } from './document';
import { joinable, joinedLine, joinFlatEdits } from './model/join-faces';
import type { StatusFn } from './status-message';
import { commitEditsOrReport } from './workspaces';

export function facesBanner(
  el: { bar: HTMLElement; text: HTMLElement; join: HTMLElement; close: HTMLElement },
  session: Pick<DocumentSession, 'facesApart' | 'dismissFacesApart' | 'onState' | 'host'>,
  status: StatusFn,
): void {
  /** The parts among them that Join Flat Faces can work on: a part's other states have no join by hand. */
  const parts = (): number[] => joinable(session.host.design, [...new Set(session.facesApart.filter((a) => a.state === null).map((a) => a.part))]);
  const render = (): void => {
    const apart = session.facesApart;
    el.bar.hidden = !apart.length;
    if (!apart.length) return;
    const faces = apart.reduce((n, a) => n + a.faces, 0);
    el.text.textContent = TEXT.faces.apart(faces, new Set(apart.map((a) => a.part)).size);
    const ids = parts();
    el.join.hidden = !ids.length;
    el.join.title = TEXT.faces.joinTip(ids.length);
  };
  el.join.textContent = TEXT.faces.join;
  el.close.textContent = TEXT.faces.dismiss;
  el.close.title = TEXT.faces.dismissTip;
  el.close.addEventListener('click', () => session.dismissFacesApart());
  el.join.addEventListener('click', () => {
    const host = session.host;
    const ids = parts();
    if (!ids.length) return;
    void commitEditsOrReport(host, TEXT.actions['mesh.joinFlat'], () => joinFlatEdits(ids, host.companion.symmetry, host.companion.links), status, joinedLine).then((refused) => {
      if (refused === null && host === session.host) session.dismissFacesApart();
    });
  });
  session.onState(render);
  render();
}

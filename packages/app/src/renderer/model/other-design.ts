// SPDX-License-Identifier: MIT
// What ends a tool that works on one design: another one in the session.

/**
 * Calls `fn` once when the session holds another design than now (a design opened, or a new one): the session tells
 * its listeners of every change, a save, an undo or an edit by hand or by Claude among them, and those keep the tool. The returned function stops
 * listening.
 */
export function onOtherDesign(session: { readonly host: unknown; onState(fn: () => void): () => void }, fn: () => void): () => void {
  const host = session.host;
  let told = false;
  return session.onState(() => {
    if (told || session.host === host) return;
    told = true;
    fn();
  });
}

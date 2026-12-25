// SPDX-License-Identifier: MIT
// What the Layers list decides without a page (Surface C Task 18B): which layer is picked, where a dragged layer lands,
// the id core gives a copy, which actions are open and why not, and the edits each action makes. Pure, so it is tested
// without a DOM; layers-panel.ts draws it.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { hasPicture } from '../palette-pictures';
import { noAnswer } from '../../core-log';

type Layer = api.PaintLayer;
type Entry = NonNullable<api.Companion['surface']>;

/** The texture list as core reads it: the companion's, or the one a design opened without it has by its palette. Null when it can't be read. */
export function listOf(h: { readonly design: api.Design; readonly companion: api.Companion }): Entry | null {
  try {
    return api.surfaceOf(h.design, h.companion);
  } catch (err) {
    noAnswer('the texture list', err);
    return null;
  }
}

/**
 * Start Layers on texture `t`: what it is and does, for the panel and the button, and why it can't, as a sentence in
 * core's words, or null when it can. One of the game's own textures becomes the design's own image.
 */
export function startChoice(h: { readonly design: api.Design; readonly companion: api.Companion }, t: api.SurfaceTexture): { readonly about: string; readonly tip: string; readonly why: string | null } {
  const p = TEXT.surface.layers.panel;
  const said = api.whyNoLayers(h.design, h.companion, t.id);
  const why = said && said[0]!.toUpperCase() + said.slice(1);
  const slot = t.place?.slot ?? ('slot' in t.source ? t.source.slot : undefined);
  const game = 'library' in t.source || ('slot' in t.source && slot !== undefined && !hasPicture(h.design, slot));
  return { about: why ?? (game ? p.plainGame(t.name) : p.plain(t.name)), tip: game ? p.startTipGame : p.startTip, why };
}

/** The layer that shows picked: `want` when the stack still has it, else the top one. */
export function pickedLayer(s: api.PaintStack, want: string | null): string {
  return s.layers.some((l) => l.id === want) ? want! : s.layers[s.layers.length - 1]!.id;
}

/**
 * Where a layer lands when dropped on a row: the place counted from the bottom (what moveLayer takes), or null when the
 * drop changes nothing. `from` and `row` are places counted from the bottom; `above` says the drop was in the row's upper half.
 */
export function dropPlace(from: number, row: number, above: boolean): number | null {
  if (from === row) return null;
  const to = above ? (from < row ? row : row + 1) : from < row ? row - 1 : row;
  return to === from ? null : to;
}

export type LayerAction = 'add' | 'addFill' | 'addImage' | 'duplicate' | 'delete' | 'up' | 'down' | 'rename' | 'toggle' | 'mask';

export interface LayerChoice {
  readonly action: LayerAction;
  readonly enabled: boolean;
  /** Why it is gray. */
  readonly why?: string;
}

/**
 * Which actions are open with layer `picked` of stack `s`: every one but those that have nothing to act on or somewhere
 * to go (the top layer can't go up), with the reason for the rest. With `entry`, a layer whose picture isn't loaded can't be
 * copied; everything else about it, and about the layers beside it, stays open.
 */
export function layerChoices(s: api.PaintStack, picked: string, entry?: Entry): LayerChoice[] {
  const t = TEXT.surface.layers.why;
  const i = s.layers.findIndex((l) => l.id === picked);
  const l = s.layers[i];
  const open = (action: LayerAction): LayerChoice => ({ action, enabled: true });
  const shut = (action: LayerAction, why: string): LayerChoice => ({ action, enabled: false, why });
  const mask = l?.mask && 'file' in l.mask;
  return [
    open('add'),
    open('addFill'),
    open('addImage'),
    !l ? shut('duplicate', t.noneHere) : mask ? shut('duplicate', t.maskedCopy) : entry && !hasPixels(entry, l) ? shut('duplicate', t.copyNotLoaded) : open('duplicate'),
    !l ? shut('delete', t.noneHere) : s.layers.length < 2 ? shut('delete', t.lastLayer) : open('delete'),
    !l ? shut('up', t.noneHere) : i === s.layers.length - 1 ? shut('up', t.alreadyTop) : open('up'),
    !l ? shut('down', t.noneHere) : i === 0 ? shut('down', t.alreadyBottom) : open('down'),
    l ? open('rename') : shut('rename', t.noneHere),
    l ? open('toggle') : shut('toggle', t.noneHere),
    l ? open('mask') : shut('mask', t.noneHere),
  ];
}

/** Whether action `a` can run on layer `want` of the picked texture's stack `s` (the top one when it isn't there): true, or why not. */
export function layerActionOpen(c: api.Companion, s: { readonly stack: api.PaintStack } | null, want: string | null, a: LayerAction): true | string {
  const none = TEXT.surface.layers.actions.notLayered;
  if (!s || !c.surface) return none;
  const locked = stackLocked(s.stack);
  if (locked) return locked;
  const x = layerChoices(s.stack, pickedLayer(s.stack, want), c.surface).find((y) => y.action === a)!;
  return x.enabled ? true : (x.why ?? none);
}

/**
 * The edit that copies layer `l`, as one step: core makes the copy (its pixels or fill, its settings, named "<name> copy") just
 * above the original, sharing its tiles, so nothing is encoded here. A text instead when it can't be made.
 */
export function duplicateEdits(texture: string, l: Layer, at: number): api.Edit[] | string {
  if (l.mask && 'file' in l.mask) return TEXT.surface.layers.why.maskedCopy;
  return [api.addLayer(texture, { like: l.id, at })];
}

/** Why nothing about these layers can be changed here, as a sentence, or null when they can be: only layers this version can't use are locked. */
export const stackLocked = (s: api.PaintStack): string | null => (s.unknown ? TEXT.surface.layers.why.unknown : null);

/** Why texture `texture`'s layers can't be shown, as sentences that name the layers at fault and what frees the others, or null when they can be. Core's rule: a hidden layer is at no fault. */
export function stackProblem(c: api.Companion, texture: string, s: api.PaintStack): string | null {
  const x = api.troubledLayers(c, texture);
  if (!x) return null;
  const t = TEXT.surface.layers.why;
  if (x.kind === 'unknown' || x.kind === 'gone') return t.unknown;
  const at = s.layers.filter((l) => x.layers.includes(l.id));
  const names = at.map((l) => l.name);
  const others = s.layers.length > at.length;
  if (x.kind === 'missing') return t.notLoaded(names, others);
  return x.kind === 'size' ? t.wrongSize(names, s.size[0], s.size[1], others) : t.noColor(names, others);
}

/** Whether layer `l`'s own pixels are there to be copied. A fill has none to miss. */
export const hasPixels = (entry: Entry, l: Layer): boolean => l.file === undefined || !!entry.pixels?.[l.file];

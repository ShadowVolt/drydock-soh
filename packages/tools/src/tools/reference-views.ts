// SPDX-License-Identifier: MIT
// read_reference's `beside` and `mark`: a reference with the ship beside it, from the same side at the same scale, and a place of the ship drawn on the references.
import { pixelsPng, readPicture, renderWithDescription, type ReferencePlane, type Vec3 } from '@drydock-soh/core/api';
import { placeText } from '../part-words';
import { questions } from '../questions';
import type { Session } from '../session';
import { ToolRefused, type ToolResult } from '../tool';
import { laidPicture } from './reference-lay';
import { planeLine } from './references';

/** The most pictures one mark returns. */
const MAX_MARKED = 6;

/** The core's refusals, as this tool's. */
function asked<T>(f: () => T): T {
  try {
    return f();
  } catch (e) {
    throw e instanceof ToolRefused ? e : new ToolRefused(`read_reference: ${(e as Error).message}`);
  }
}

/** A picture, at most `size` pixels a side, in the middle of a white square of its longer side: the frame of the reference's camera. */
function squared(bytes: Uint8Array, size: number): Uint8Array {
  const p = readPicture(bytes, { maxSide: size });
  const side = Math.max(p.width, p.height);
  const out = new Uint8Array(side * side * 4).fill(255);
  const left = Math.floor((side - p.width) / 2), top = Math.floor((side - p.height) / 2);
  for (let y = 0; y < p.height; y++) {
    out.set(p.pixels.subarray(y * p.width * 4, (y + 1) * p.width * 4), ((top + y) * side + left) * 4);
  }
  for (let i = 3; i < out.length; i += 4) out[i] = 255;
  return pixelsPng(side, side, out);
}

/**
 * The reference and the ship in one picture: the ship rendered from questions.referenceCamera in the look 'form', the reference beside it at the same feet a pixel, both `size` pixels high. The text has
 * the plane's line, and what one foot is in pixels.
 */
export async function besideShip(s: Session, plane: ReferencePlane, size: number): Promise<ToolResult> {
  if (!(Number.isFinite(plane.widthFt) && plane.widthFt > 0)) {
    throw new ToolRefused(`read_reference: ${plane.id} has no scale; give it one with add_or_change_reference (width_ft, or scale by two points)`);
  }
  const laid = await laidPicture(s, 'read_reference', plane);
  const design = s.requireDoc('read_reference').design;
  const camera = asked(() => questions.referenceCamera(laid));
  const ship = asked(() => renderWithDescription(design, { view: camera, size, look: 'form', labels: false, state: { doors: 'stored', gear: 'stored', canUnlockDoors: true } }));
  const png = asked(() => questions.sideBySide([{ png: squared(laid.png, size), title: plane.id }, { png: ship.png, title: 'ship' }]));
  const pixels = Number((size / camera.orthoHeight!).toFixed(2));
  const text = `${planeLine(s, plane)}\nLeft the reference, right the ship from the same side in the Form look; 1 ft is ${pixels} pixels in both, and both are centered on the reference's center.`;
  return { text, images: [{ png: new Uint8Array(png), description: text }] };
}

/** A place on each of these references, a picture each, and in words where it is on it in pixels, or that it lies outside. At most 6 pictures; the rest are named. */
export async function markedOn(s: Session, planes: readonly ReferencePlane[], at: Vec3, size: number): Promise<ToolResult> {
  const lines: string[] = [];
  const images: { png: Uint8Array; description: string }[] = [];
  const rest: string[] = [];
  let failed: Error | null = null;
  for (const p of planes) {
    if (images.length === MAX_MARKED) {
      rest.push(p.id);
      continue;
    }
    try {
      const laid = await laidPicture(s, 'read_reference', p);
      const m = asked(() => questions.markPlace(laid, at, size));
      const where = `pixel (${m.px.map((x) => Math.round(x)).join(', ')}) of its own picture`;
      const line = `${p.id} (${p.view === null ? 'chosen plane' : `${p.view} side`}): ${m.onPicture ? where : `outside the picture, at ${where}`}`;
      lines.push(line);
      images.push({ png: new Uint8Array(m.png), description: line });
    } catch (e) {
      if (!(e instanceof ToolRefused)) throw e;
      failed = e;
      lines.push(`${p.id} was left out: ${e.message.replace(/^read_reference: /, '')}`);
    }
  }
  if (!images.length) throw failed ?? new ToolRefused('read_reference: there is no reference to mark');
  if (rest.length) lines.push(`Not shown, as one call shows ${MAX_MARKED}: ${rest.join(', ')}; name one with id.`);
  return { text: [`The place ${placeText(at)}:`, ...lines].join('\n'), images };
}

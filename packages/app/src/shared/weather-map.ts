// SPDX-License-Identifier: MIT
// A weather's two maps as the card has them: half floats, with the smaller ones. Some 80 ms a globe, so the clouds' thread makes them (worker/clouds-worker.ts), and the page only gives them to the card (renderer/preview/cloud-look.ts).
import { DataUtils } from 'three';
import type { PreviewWeather } from '@drydock-soh/core-rs';

export interface MapLevel {
  readonly data: Uint16Array<ArrayBuffer>;
  readonly width: number;
  readonly height: number;
}

/**
 * The shaders read nothing but the difference of the two logarithms, so both are given less the same number, by which they lie near 0 where clouds are: there a half float is finest.
 * The smaller ones are made here: a card need not make them of half floats, and then the map would be black.
 */
export function weatherMap(w: PreviewWeather): MapLevel[] {
  let sum = 0;
  let clouded = 0;
  for (let i = 0; i < w.logs.length; i += 2) {
    if (w.logs[i + 1]! <= w.logs[i]!) continue;
    sum += w.logs[i]!;
    clouded++;
  }
  const less = clouded ? sum / clouded : 0;
  let level: Level = { data: w.logs.map((x) => x - less), width: w.wide, height: w.tall };
  const levels = [level];
  while (level.width > 1 || level.height > 1) levels.push((level = halved(level)));
  return levels.map((l) => ({ data: Uint16Array.from(l.data, DataUtils.toHalfFloat), width: l.width, height: l.height }));
}

interface Level {
  readonly data: Float32Array;
  readonly width: number;
  readonly height: number;
}
/** The next smaller one: each texel the mean of four, two values a texel. */
function halved({ data, width, height }: Level): { data: Float32Array<ArrayBuffer>; width: number; height: number } {
  const [w, h] = [Math.max(1, width >> 1), Math.max(1, height >> 1)];
  const out = new Float32Array(w * h * 2);
  for (let y = 0; y < h; y++) {
    const rows = [Math.min(y * 2, height - 1) * width, Math.min(y * 2 + 1, height - 1) * width];
    for (let x = 0; x < w; x++) {
      const columns = [Math.min(x * 2, width - 1), Math.min(x * 2 + 1, width - 1)];
      for (let c = 0; c < 2; c++) out[(y * w + x) * 2 + c] = (data[(rows[0]! + columns[0]!) * 2 + c]! + data[(rows[0]! + columns[1]!) * 2 + c]! + data[(rows[1]! + columns[0]!) * 2 + c]! + data[(rows[1]! + columns[1]!) * 2 + c]!) / 4;
    }
  }
  return { data: out, width: w, height: h };
}

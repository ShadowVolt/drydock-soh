// SPDX-License-Identifier: MIT
// Works out the sky of Preview once, in a thread of its own (some seconds of numbers, which would stop the page), and gives it to the page
// with the game's pictures for it. renderer/preview/sky.ts asks and ends it.
import { SKY_PICTURES, type SkyAnswer, type SkyAsk, type SkyMade, type SkyPicture } from '../shared/sky-protocol';
import { Dice, nebulaAt, placeOf, starlight, TABLE, type Vec3 } from './sky/place';
import { fallenTogether, galaxyStars, gasAt, gasOffset, gasPattern, nearStars, nebulaCloud, nebulaVolume } from './sky/shapes';
import brightness from './sky/pictures/galaxy-brightness.png?inline';
import star from './sky/pictures/Star.png?inline';
import dot from './sky/pictures/StarSpriteDot.png?inline';
import smoke from './sky/pictures/smoketransparent.png?inline';
import noise from './sky/pictures/TerNoise.png?inline';
import rock from './sky/pictures/txAsteroids.png?inline';
import sun1 from './sky/pictures/txSun1.png?inline';
import sun2 from './sky/pictures/txSun2.png?inline';
import sun3 from './sky/pictures/txSun3.png?inline';
import sun4 from './sky/pictures/txSun4.png?inline';
import sun5 from './sky/pictures/txSun5.png?inline';
import sun6 from './sky/pictures/txSun6.png?inline';
import sun7 from './sky/pictures/txSun7.png?inline';
import sunGlow from './sky/pictures/txSunGlow.png?inline';

const FILES: Readonly<Record<SkyPicture, string>> = { dot, smoke, rock, star, noise, sunGlow, sun1, sun2, sun3, sun4, sun5, sun6, sun7 };

/** The worker's own global, which the page's types don't have. */
const thread = globalThis as unknown as {
  postMessage(m: SkyAnswer, give?: Transferable[]): void;
  addEventListener(type: 'message', fn: (e: MessageEvent<SkyAsk>) => void): void;
};

/** A picture inside the bundle, its colors and its alpha as they are stored. The page's rule lets nothing be fetched from a data address, so it is read by hand. */
function decode(address: string, imageOrientation: 'flipY' | 'none' = 'flipY'): Promise<ImageBitmap> {
  const bytes = Uint8Array.from(atob(address.slice(address.indexOf(',') + 1)), (c) => c.charCodeAt(0));
  return createImageBitmap(new Blob([bytes], { type: 'image/png' }), { colorSpaceConversion: 'none', premultiplyAlpha: 'none', imageOrientation });
}

async function galaxyTable(): Promise<Uint8Array> {
  const picture = await decode(brightness, 'none');
  const c = new OffscreenCanvas(TABLE, TABLE).getContext('2d')!;
  c.drawImage(picture, 0, 0);
  return c.getImageData(0, 0, TABLE, TABLE).data.filter((_v, i) => i % 4 === 0) as unknown as Uint8Array;
}

async function make({ place }: SkyAsk): Promise<{ made: SkyMade; give: Transferable[] }> {
  const table = await galaxyTable();
  let { sector, system } = placeOf(table, place);
  let { nebula, dice } = nebulaAt(sector);
  let { cloud, far } = nebulaCloud(nebula);
  for (let next = place + 1; cloud && fallenTogether(cloud.particles); next++) {
    ({ sector, system } = placeOf(table, next));
    ({ nebula, dice } = nebulaAt(sector));
    ({ cloud, far } = nebulaCloud(nebula));
  }
  const galaxy = galaxyStars(table, sector, dice);
  const near = nearStars(table, sector, system.at);
  const at = sector.map((s, k) => s + system.at[k]! / 10) as unknown as Vec3;
  const way = nebula && (nebula.middle.map((m, k) => m - at[k]!) as unknown as Vec3);
  const density = way ? gasAt(Math.hypot(...way) * 10) : 0;
  const pictures = Object.fromEntries(await Promise.all(SKY_PICTURES.map(async (p) => [p, await decode(FILES[p])] as const))) as Record<SkyPicture, ImageBitmap>;
  const suns = new Dice(place);
  const made: SkyMade = {
    at,
    turned: system.turned,
    starlight: starlight(table, sector),
    far,
    galaxy,
    near,
    nebula: cloud && way ? { particles: cloud.particles, volume: nebulaVolume(cloud.particles), way } : null,
    gas: cloud && density > 0 ? { pattern: gasPattern(), color: cloud.gas, density, offset: gasOffset(place) } : null,
    corona: [0, 1, 2, 3].map(() => `sun${suns.roll(7)}` as SkyPicture),
    pictures,
  };
  const give: Transferable[] = [far.buffer, galaxy.buffer, near.buffer, ...Object.values(pictures)];
  if (made.nebula) give.push(made.nebula.particles.buffer, made.nebula.volume.cells.buffer);
  if (made.gas) give.push(made.gas.pattern.buffer);
  return { made, give };
}

thread.addEventListener('message', ({ data }) => {
  make(data).then(
    ({ made, give }) => thread.postMessage({ made }, give),
    (e: unknown) => thread.postMessage({ failed: String((e as Error).stack ?? e) }),
  );
});

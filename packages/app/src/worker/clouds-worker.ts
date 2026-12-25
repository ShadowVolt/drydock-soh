// SPDX-License-Identifier: MIT
// Works out once what the clouds are drawn by, the weather's maps and the two noises: some tenths of a second to a second, which neither the page nor the ground's tiles should wait for. renderer/preview/clouds.ts asks and ends it.
import { op, useCoreSync } from '@drydock-soh/core-rs';
import type { CloudsAnswer, CloudsAsk } from '../shared/clouds-protocol';
import { weatherMap } from '../shared/weather-map';

/** The worker's own global, which the page's types don't have. */
const thread = globalThis as unknown as {
  postMessage(m: CloudsAnswer, give: readonly ArrayBuffer[]): void;
  addEventListener(type: 'message', fn: (e: MessageEvent<CloudsAsk>) => void): void;
};

thread.addEventListener('message', ({ data }) => {
  try {
    useCoreSync(data.core);
    const weather = Array.from({ length: data.globes }, (_, of) => {
      const w = op('preview.weather', { of });
      return w && { ...w, map: weatherMap(w) };
    });
    const { cloud, blue } = op('preview.cloudNoise', {});
    const give = [cloud, blue, ...weather.flatMap((w) => (w ? [w.logs, ...w.map.map((l) => l.data)] : []))].map((x) => x.buffer as ArrayBuffer);
    thread.postMessage({ made: { weather, cloud, blue } }, give);
  } catch (e) {
    thread.postMessage({ failed: String((e as Error).stack ?? e) }, []);
  }
});

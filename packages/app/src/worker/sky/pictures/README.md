# Pictures of the game's sky

These 14 files are for the sky of Preview (`../../sky-worker.ts`). They come from the official Shores of Hazeron repository (`OpenShoresMain@063e763`, folders under `resources/`). The official LICENSE is kept beside them, unchanged.

| File | Shows | From |
|---|---|---|
| StarSpriteDot.png | A far star | client/scene/shard-01/data, unchanged |
| Star.png | A near star | atoms/bundle/data, unchanged |
| smoketransparent.png | The glow of the galaxy's stars | atoms/bundle/data, unchanged |
| txAsteroids.png | A nebula's particles | atoms/bundle/data, unchanged |
| TerNoise.png | The sun's surface | atoms/shards/02/data, unchanged |
| txSunGlow.png, txSun1.png to txSun7.png | The sun's glow and corona | atoms/bundle/data, the .bmp files of the same names. All are gray, so each is saved as a gray PNG with the same values |
| galaxy-brightness.png | How many stars each sector has | atoms/shards/02/data/ShoresOfHazeron.png (2.75 MB). The game reads one pixel of it for each sector. This file holds only those: 251 by 251, each the largest of its red, green and blue |

// SPDX-License-Identifier: MIT
// `npm run icon`: rebuilds every icon file in this folder from the geometry in gen.cjs and variants.cjs.
//   1. writes the three SVGs;
//   2. renders them in an offscreen Electron window at a device scale of 1, so each PNG is pixel-exact;
//   3. writes png/<N>x<N>.png (the set electron-builder wants for Linux; 512 is also the Claude extension's icon)
//      and icon.ico for Windows.
// The 16, 24 and 32 px images come from the small SVGs, drawn on their own pixel grids; 48 px and up come from the
// master. The ICO stores every size as a PNG, so Windows gets the small images as drawn and not resampled.
const { app, BrowserWindow } = require('electron');
const fs = require('node:fs');
const path = require('node:path');
const { writeAll } = require('./gen.cjs');

const here = __dirname;
/** Which SVG each size is rendered from. */
const SOURCES = [
  { svg: 'drydock-icon-small.svg', sizes: [16, 32] },
  { svg: 'drydock-icon-small-24.svg', sizes: [24] },
  { svg: 'drydock-icon.svg', sizes: [48, 64, 128, 256, 512] },
];
const ICO_SIZES = [16, 24, 32, 48, 64, 128, 256];

/** An ICO file of PNG-encoded images: ICONDIR, one 16-byte entry per image, then the PNGs. */
function ico(images) {
  const dir = Buffer.alloc(6 + 16 * images.length);
  dir.writeUInt16LE(0, 0);
  dir.writeUInt16LE(1, 2); // type: icon
  dir.writeUInt16LE(images.length, 4);
  let offset = dir.length;
  images.forEach(({ size, png }, i) => {
    const at = 6 + 16 * i;
    dir.writeUInt8(size >= 256 ? 0 : size, at); // width; 0 means 256
    dir.writeUInt8(size >= 256 ? 0 : size, at + 1); // height
    dir.writeUInt8(0, at + 2); // no palette
    dir.writeUInt8(0, at + 3);
    dir.writeUInt16LE(1, at + 4); // planes
    dir.writeUInt16LE(32, at + 6); // bits per pixel
    dir.writeUInt32LE(png.length, at + 8);
    dir.writeUInt32LE(offset, at + 12);
    offset += png.length;
  });
  return Buffer.concat([dir, ...images.map((i) => i.png)]);
}

async function main() {
  writeAll(here);
  const win = new BrowserWindow({ width: 600, height: 600, show: false, transparent: true, frame: false, webPreferences: { offscreen: true } });
  const pngs = new Map();
  for (const { svg, sizes } of SOURCES) {
    const uri = `data:image/svg+xml;base64,${fs.readFileSync(path.join(here, svg)).toString('base64')}`;
    for (const size of sizes) {
      const html = `<html><body style="margin:0;background:transparent"><img src="${uri}" width="${size}" height="${size}" style="display:block"></body></html>`;
      await win.loadURL(`data:text/html;base64,${Buffer.from(html).toString('base64')}`);
      await new Promise((r) => setTimeout(r, 200));
      const image = await win.webContents.capturePage({ x: 0, y: 0, width: size, height: size });
      const got = image.getSize();
      if (got.width !== size || got.height !== size) throw new Error(`${svg} at ${size}: captured ${got.width}x${got.height}`);
      pngs.set(size, image.toPNG());
    }
  }
  fs.mkdirSync(path.join(here, 'png'), { recursive: true });
  for (const [size, png] of pngs) fs.writeFileSync(path.join(here, 'png', `${size}x${size}.png`), png);
  fs.writeFileSync(path.join(here, 'icon.ico'), ico(ICO_SIZES.map((size) => ({ size, png: pngs.get(size) }))));
}

app.commandLine.appendSwitch('force-device-scale-factor', '1');
app.disableHardwareAcceleration();
app.whenReady().then(main).then(
  () => app.exit(0),
  (e) => {
    fs.writeSync(2, `${e && e.stack ? e.stack : String(e)}\n`);
    app.exit(1);
  },
);

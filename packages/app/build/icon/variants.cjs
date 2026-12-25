// SPDX-License-Identifier: MIT
// The icons this folder ships. Every number is a plan dimension (see gen.cjs); nothing is a screen coordinate
// except ox/oy, the whole-pixel origin of the small icons.
const G = require('./gen.cjs');
const P = G.PAL;
const MID = '#787d84'; // one extra step between the light grey and the panel greys, used on the bowl only
const col = { tile: P.slate, tileEdge: P.g2, wallL: P.light, rim: P.w1, inSpine: P.g2, inTop: P.g4, inArc: P.g3,
  water: P.navy, waterDark: P.navyDeep, vert: P.w2, vertEdge: P.slate, amber: P.amber, amberHi: P.amberHi };
const tones = [[0.7, P.w2], [0.3, P.w1], [-0.1, P.light], [-9, P.g4]];

// master (48 px and up): isometric D basin
const master = {
  W: 90, H: 100, t: 12, h: 28, hw: 21, fitW: 206, fitH: 206, dx: -4, dy: -5, rx: 52, col, tileBorder: 2,
  bands: [[-90, -54, P.light], [-54, -20, MID], [-20, 14, P.g4], [14, 45, P.g3]],
  verts: ['a', 'e', 'd', 'b'], sel: 'b', vSize: 8, vSel: 12, vStroke: 2.5, vCore: 5,
  waterShade: { du: 7, dv: -4 }, wire: [['a', 'b', P.amber, 3], ['b', 'b0', P.amber, 3]],
  hull: { kind: 'ridge', cu: 48, cv: 50, L: 62, B: 27, zw: 21, zd: 26, zr: 33, tones, shadow: [5, -3] },
};
// small (32, 24, 16 px): the same basin as an upright D on a whole-pixel grid, with no vertex markers.
// The 32 grid uses even numbers only, so the same file is exact at 16; 24 gets its own grid.
const smallBase = { proj: 'top', kz: 1, vis: { arcEnd: 0, spine: false }, col, seam: 0, verts: [], bands: [[-90, -45, P.light], [-45, 0, P.g4]] };
const hullS = { kind: 'ridge', flat: true, bowRise: 0, transom: 0.5, fills: [P.w2, P.light], seam: 0 };
const small32 = { ...smallBase, grid: 32, snapTo: 2, W: 20, H: 24, t: 4, h: 4, hw: 2, ox: 6, oy: 30, rx: 6,
  hull: { ...hullS, shoulder: 0.1, cu: 9, cv: 13, L: 10, B: 6, zw: 2, zd: 2, zr: 2 } };
const small24 = { ...smallBase, grid: 24, W: 14, H: 17, t: 3, h: 3, hw: 2, ox: 5, oy: 22, rx: 5,
  hull: { ...hullS, shoulder: 1 / 8, cu: 7, cv: 9, L: 8, B: 4, zw: 2, zd: 2, zr: 2 } };
module.exports = {
  'drydock-icon': () => G.buildMaster(master),
  'drydock-icon-small': () => G.buildSmall(small32),
  'drydock-icon-small-24': () => G.buildSmall(small24),
};

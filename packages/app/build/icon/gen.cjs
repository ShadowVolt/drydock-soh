// SPDX-License-Identifier: MIT
// Drydock icon geometry.
//
// Nothing here is placed by eye. A true 2D plan of the letter D (straight
// spine, two straight arms, a sampled semicircular bowl, and its exact inward
// offset for the basin) is pushed through one projection, then extruded.
//   iso (master):   sx = (u + v) cos30,  sy = (u - v) sin30 - z      exact isometric
//   top (small):    sx = u,              sy = -(v + kz z)             plan oblique: the D stays upright and true,
//                                                                     height slides straight up the screen
//   dim (unused):   sx = (u + v),        sy = (u - v) / 2 - z         2:1 dimetric, tried for the small icons and dropped
// Small icons are built on their own whole-pixel grid, so plan units are pixels.
//
// Plan axes: u runs along the D's baseline (screen down-right), v runs up the
// spine (screen up-right), z is height.
//
// Run through `npm run icon` (render.cjs), which writes the SVGs, then the PNGs and the ICO from them.
const fs = require('fs'), path = require('path');
const C30 = Math.cos(Math.PI / 6), S30 = 0.5;

const PAL = {
  slate: '#222428', g1: '#2c2f33', g2: '#34373c', g3: '#41444a', g4: '#575b62',
  light: '#9aa0a6', w1: '#dfe2e6', w2: '#f4f5f7', amber: '#f0a030', amberHi: '#ffd27a',
  navy: '#14285c', navyDeep: '#0f1e45',
};

// ---------- plan ----------
// D outline inset by d: corner, lower arm, bowl (arc about (W-R, R)), upper arm, corner.
function dPlan(W, H, d, arcN) {
  const R = H / 2, cx = W - R, cy = R, r = R - d, pts = [[d, d]];
  for (let i = 0; i <= arcN; i++) {
    const a = -Math.PI / 2 + Math.PI * i / arcN;
    pts.push([cx + r * Math.cos(a), cy + r * Math.sin(a)]);
  }
  pts.push([d, H - d]);
  return pts;
}
function arcPts(W, H, d, a0, a1, n) {
  const R = H / 2, cx = W - R, cy = R, r = R - d, out = [];
  for (let i = 0; i <= n; i++) {
    const a = (a0 + (a1 - a0) * i / n) * Math.PI / 180;
    out.push([cx + r * Math.cos(a), cy + r * Math.sin(a)]);
  }
  return out;
}

// ---------- projection ----------
// Each projector carries the direction towards the camera, used for culling and depth order.
function projector(kind, S, ox, oy, kz) {
  let P;
  if (kind === 'iso') { P = (u, v, z) => [ox + (u + v) * C30 * S, oy + ((u - v) * S30 - z) * S]; P.view = [1, -1, 1]; }
  else if (kind === 'dim') { P = (u, v, z) => [ox + (u + v) * S, oy + ((u - v) * 0.5 - z) * S]; P.view = [1, -1, 1]; }
  else { // 'top': plan oblique. The plan stays a true upright D; height slides straight up the screen by kz.
    P = (u, v, z) => [ox + u * S, oy - (v + z * kz) * S]; P.view = [0, -kz, 1];
  }
  return P;
}
const f = n => (Math.round(n * 100) / 100).toString();
const poly = pts => pts.map(p => f(p[0]) + ',' + f(p[1])).join(' ');
const dpath = pts => 'M' + pts.map(p => f(p[0]) + ' ' + f(p[1])).join('L') + 'Z';

// ---------- hulls (all in plan units; length runs along v, bow towards +v) ----------
const two = v => [{ v }, { v: [...v].reverse() }];
// faceted hull: pointed bow, narrow transom, deck folded along a raised centre ridge
function hullRidge(o) {
  const { cu, cv, L, B, zw, zd, zr } = o, ca = Math.cos((o.rot || 0) * Math.PI / 180), sa = Math.sin((o.rot || 0) * Math.PI / 180);
  const T = (l, w, z) => [cu + w * ca + l * sa, cv + l * ca - w * sa, z]; // rot turns the bow from +v towards +u
  const sh = o.shoulder == null ? 0.05 : o.shoulder, tw = o.transom == null ? 0.3 : o.transom;
  const sL = T(-L / 2, -B * tw, zd), sR = T(-L / 2, B * tw, zd), mL = T(L * sh, -B / 2, zd), mR = T(L * sh, B / 2, zd);
  const bow = T(L / 2, 0, zd + (zr - zd) * (o.bowRise == null ? 0.4 : o.bowRise)), rS = T(-L / 2, 0, zr), rM = T(L * sh, 0, zr);
  const out = [...two([sL, mL, rM, rS]), ...two([mL, bow, rM]), ...two([rS, rM, mR, sR]), ...two([rM, bow, mR])];
  if (o.fills) out.forEach((fc, i) => fc.fill = o.fills[i < 4 ? 0 : 1]); // port / starboard tones set by hand when the deck is flat
  if (o.flat) return out;
  const k = o.tuck == null ? 0.7 : o.tuck, w = p => [cu + (p[0] - cu) * k, cv + (p[1] - cv) * 0.92, zw];
  const ring = [sL, mL, bow, mR, sR];
  for (let i = 0; i < 4; i++) out.push(...two([ring[i], ring[i + 1], w(ring[i + 1]), w(ring[i])]));
  out.push(...two([sR, rS, sL, w(sL), w(sR)]));
  return out;
}
const HULLS = { ridge: hullRidge };

// flat-shaded mesh: backface cull, painter sort, tone picked from a short ramp
function renderMesh(P, faces, tones, light, fillAll) {
  const view = P.view, out = [];
  for (const fc of faces) {
    const [a, b, c] = fc.v;
    const e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]], e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    const l = Math.hypot(...n); n = n.map(x => x / l);
    if (n[0] * view[0] + n[1] * view[1] + n[2] * view[2] <= 1e-9) continue;
    const sh = n[0] * light[0] + n[1] * light[1] + n[2] * light[2];
    let tone = fillAll || fc.fill;
    if (!tone) { tone = tones[tones.length - 1][1]; for (const [th, col] of tones) if (sh >= th) { tone = col; break; } }
    const cen = fc.v.reduce((s, p) => s + (p[0] * view[0] + p[1] * view[1] + p[2] * view[2]), 0) / fc.v.length;
    out.push({ cen, svg: `<polygon points="${poly(fc.v.map(p => P(...p)))}" fill="${tone}" stroke="${tone}" stroke-width="${fc.seam == null ? 0.4 : fc.seam}" stroke-linejoin="round"/>` });
  }
  out.sort((x, y) => x.cen - y.cen);
  return out.map(o => o.svg).join('');
}
const LIGHT = (() => { const v = [-0.35, -0.6, 0.72], l = Math.hypot(...v); return v.map(x => x / l); })();

// ---------- the basin, shared by master and small ----------
// o: W,H (plan size), t (rim width), h (wall height), hw (water level), ledge {w,z} optional
function basin(P, o, id) {
  const { W, H, t, h, hw } = o, c = o.col, N = o.arcN || 72, R = H / 2;
  const at = (pts, z) => pts.map(p => P(p[0], p[1], z));
  const seam = o.seam == null ? 0.5 : o.seam;
  const wall = (pts, z0, z1, fill) => `<polygon points="${poly([...at(pts, z1), ...at([...pts].reverse(), z0)])}" fill="${fill}" stroke="${fill}" stroke-width="${seam}" stroke-linejoin="round"/>`;
  const ledge = o.ledge, tin = ledge ? t + ledge.w : t;
  // which faces the camera sees: iso/dimetric see the bowl's outside up to 45 deg and the spine's inner face;
  // the plan-oblique view sees the bowl's outside up to 0 deg and no spine face
  const vis = o.vis || { arcEnd: 45, spine: true };
  let defs = `<clipPath id="${id}hole"><path d="${dpath(at(dPlan(W, H, t, N), h))}"/></clipPath>`;
  if (ledge) defs += `<clipPath id="${id}hole2"><path d="${dpath(at(dPlan(W, H, tin, N), ledge.z))}"/></clipPath>`;
  defs += `<clipPath id="${id}water"><path d="${dpath(at(dPlan(W, H, tin, N), hw))}"/></clipPath>`;
  let s = '', proud = '';
  // outer faces towards the viewer: the lower arm's wall, then the bowl up to its silhouette at 45 deg
  s += wall([[0, 0], [W - R, 0]], 0, h, c.wallL);
  for (const [a0, a1, col] of o.bands) s += wall(arcPts(W, H, 0, a0, a1, Math.max(2, Math.ceil(Math.abs(a1 - a0) / 2.5))), 0, h, col);
  // inner faces towards the viewer: spine, upper arm, and the bowl from 45 to 90 deg
  const inner = (d, z0, z1) => (vis.spine ? wall([[d, d], [d, H - d]], z0, z1, c.inSpine) : '') + wall([[d, H - d], [W - R, H - d]], z0, z1, c.inTop) + wall(arcPts(W, H, d, 90, vis.arcEnd, 24), z0, z1, c.inArc);
  s += `<g clip-path="url(#${id}hole)"><path d="${dpath(at(dPlan(W, H, t, N), h))}" fill="${c.water}"/>`;
  if (ledge) s += inner(t, ledge.z, h) + `<path d="${dpath(at(dPlan(W, H, t, N), ledge.z))}" fill="${c.ledge}"/><g clip-path="url(#${id}hole2)">` + inner(tin, hw, ledge.z);
  else s += inner(t, hw, h);
  const waterPts = dPlan(W, H, tin, N);
  s += `<path d="${dpath(at(waterPts, hw))}" fill="${c.water}"/>`;
  if (o.waterShade) { // shade thrown on the water by the spine and upper arm: the water outline, slid in plan
    const moved = waterPts.map(p => [p[0] + o.waterShade.du, p[1] + o.waterShade.dv]);
    s += `<g clip-path="url(#${id}water)"><path d="${dpath(at(waterPts, hw))}" fill="${c.waterDark}"/><path d="${dpath(at(moved, hw))}" fill="${c.water}"/></g>`;
  }
  if (o.waterBand) { // one lighter band across the water, parallel to the spine
    const b = o.waterBand;
    s += `<g clip-path="url(#${id}water)"><polygon points="${poly(at([[b.u0, -H], [b.u1, -H], [b.u1, 2 * H], [b.u0, 2 * H]], hw))}" fill="${c.waterLight}"/></g>`;
  }
  if (o.hull) {
    const hl = o.hull, faces = HULLS[hl.kind](hl);
    if (hl.seam != null) faces.forEach(fc => fc.seam = hl.seam);
    if (hl.shadow) { // the hull's own shade on the water: its faces flattened to the waterline and slid
      const flat = faces.map(fc => ({ v: fc.v.map(p => [p[0] + hl.shadow[0], p[1] + hl.shadow[1], hw]), seam: 0 }));
      s += `<g clip-path="url(#${id}water)">` + renderMesh(P, flat, [], [0, 0, 1], c.waterDark) + `</g>`;
    }
    if (!hl.proud) s += renderMesh(P, faces, hl.tones, LIGHT);
    else proud = renderMesh(P, faces, hl.tones, LIGHT);
  }
  if (ledge) s += `</g>`;
  s += `</g>`;
  const outerTop = at(dPlan(W, H, 0, N), h), innerTop = at(dPlan(W, H, t, N), h);
  s += `<path fill-rule="evenodd" d="${dpath(outerTop)}${dpath(innerTop)}" fill="${c.rim}"/>`;
  if (proud) { // a hull taller than the rim: it hides the far rim, and the near rim hides its foot.
    // Clip = everything on screen above the near edge of the opening (the opening's lower chain, closed over the top).
    let iL = 0, iR = 0; innerTop.forEach((p, i) => { if (p[0] < innerTop[iL][0]) iL = i; if (p[0] > innerTop[iR][0]) iR = i; });
    const chain = []; for (let i = iL; ; i = (i + 1) % innerTop.length) { chain.push(innerTop[i]); if (i === iR) break; }
    const lowY = Math.max(...chain.map(p => p[1])), other = []; for (let i = iR; ; i = (i + 1) % innerTop.length) { other.push(innerTop[i]); if (i === iL) break; }
    const near = Math.max(...other.map(p => p[1])) > lowY ? other.reverse() : chain;
    defs += `<clipPath id="${id}proud"><path d="${dpath([...near, [near[near.length - 1][0], -999], [near[0][0], -999]])}"/></clipPath>`;
    s += `<g clip-path="url(#${id}proud)">${proud}</g>`;
  }
  // vertices: plan corners of the outline; a trailing 0 means the foot of that corner (z = 0)
  const V = { a: [0, 0], b: [W - R, 0], c: [W, R], d: [W - R, H], e: [0, H], i: [t, t], j: [W - R, t], k: [W - R, H - t], l: [t, H - t] };
  const vp = k => Array.isArray(k) ? P(...k) : k.endsWith('0') ? P(...V[k[0]], 0) : P(...V[k], h);
  for (const [k1, k2, col, w] of o.wire || []) {
    const A = vp(k1), B = vp(k2);
    s += `<line x1="${f(A[0])}" y1="${f(A[1])}" x2="${f(B[0])}" y2="${f(B[1])}" stroke="${col}" stroke-width="${w}" stroke-linecap="${o.wireCap || 'butt'}"/>`;
  }
  // hull vertices (edit-mode markers on the model itself): o.hullVerts = [[l, w, z, selected]]
  const marks = (o.verts || []).map(k => ({ p: vp(k), sel: k === o.sel }));
  for (const [u, v, z, sel] of o.hullVerts || []) marks.push({ p: P(u, v, z), sel: !!sel });
  for (const m of marks) {
    let [x, y] = m.p; const sel = m.sel, sz = sel ? o.vSel : o.vSize;
    if (o.vSnap) { x = Math.round(x - sz / 2) + sz / 2; y = Math.round(y - sz / 2) + sz / 2; }
    const sw = o.vStroke;
    s += `<rect x="${f(x - sz / 2 - sw)}" y="${f(y - sz / 2 - sw)}" width="${f(sz + 2 * sw)}" height="${f(sz + 2 * sw)}" fill="${c.vertEdge}"/>`;
    s += `<rect x="${f(x - sz / 2)}" y="${f(y - sz / 2)}" width="${f(sz)}" height="${f(sz)}" fill="${sel ? c.amber : c.vert}"/>`;
    if (sel && o.vCore) s += `<rect x="${f(x - o.vCore / 2)}" y="${f(y - o.vCore / 2)}" width="${o.vCore}" height="${o.vCore}" fill="${c.amberHi}"/>`;
  }
  return { defs, body: s };
}

function tile(size, o) {
  const c = o.col;
  let s = `<rect width="${size}" height="${size}" rx="${o.rx}" fill="${c.tile}"/>`;
  if (o.tileBorder) { const b = o.tileBorder; s += `<rect x="${b / 2}" y="${b / 2}" width="${size - b}" height="${size - b}" rx="${o.rx - b / 2}" fill="none" stroke="${c.tileEdge}" stroke-width="${b}"/>`; }
  return s;
}

// master: 256 grid, exact isometric, fitted to the tile from the projected bounds
function buildMaster(o) {
  const { W, H, h } = o, size = 256, kind = o.proj || 'iso', P0 = projector(kind, 1, 0, 0, o.kz), all = [];
  for (const p of dPlan(W, H, 0, 72)) { all.push(P0(p[0], p[1], 0)); all.push(P0(p[0], p[1], h)); }
  const xs = all.map(p => p[0]), ys = all.map(p => p[1]);
  const x0 = Math.min(...xs), x1 = Math.max(...xs), y0 = Math.min(...ys), y1 = Math.max(...ys);
  const S = Math.min(o.fitW / (x1 - x0), o.fitH / (y1 - y0));
  const P = projector(kind, S, size / 2 - (x0 + x1) / 2 * S + (o.dx || 0), size / 2 - (y0 + y1) / 2 * S + (o.dy || 0), o.kz);
  const b = basin(P, o, 'm');
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256"><defs>${b.defs}</defs>${tile(size, o)}${b.body}</svg>\n`;
}

// small: its own pixel grid (o.grid px), plan in whole pixels; o.proj 'top' (shipped) or dimetric.
// Tone-band joints on the bowl are moved to the nearest whole pixel column.
function buildSmall(o) {
  const size = o.grid, top = o.proj === 'top', P = projector(top ? 'top' : 'dim', 1, o.ox, o.oy, o.kz || 1), R = o.H / 2, cx = o.W - R;
  const colX = a => { const r = a * Math.PI / 180; return top ? cx + R * Math.cos(r) : cx + R * Math.cos(r) + R + R * Math.sin(r); };
  const snapAngle = a => { // bisection for the bowl angle whose screen column is whole
    if (a <= -90 || a >= (top ? 0 : 45)) return a;
    const target = Math.round(colX(a) / (o.snapTo || 1)) * (o.snapTo || 1); let lo = -90, hi = top ? 0 : 45;
    for (let i = 0; i < 40; i++) { const m = (lo + hi) / 2; if (colX(m) < target) lo = m; else hi = m; }
    return lo;
  };
  const bands = o.bands.map(([a0, a1, col]) => [snapAngle(a0), snapAngle(a1), col]);
  const b = basin(P, { ...o, bands, vSnap: true }, 's');
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}" width="${size}" height="${size}"><defs>${b.defs}</defs>${tile(size, o)}${b.body}</svg>\n`;
}

/** Writes every icon in variants.cjs as <name>.svg in `dir`; returns the names. */
function writeAll(dir) {
  const variants = require('./variants.cjs');
  for (const [name, fn] of Object.entries(variants)) fs.writeFileSync(path.join(dir, name + '.svg'), fn());
  return Object.keys(variants);
}

module.exports = { PAL, buildMaster, buildSmall, writeAll };

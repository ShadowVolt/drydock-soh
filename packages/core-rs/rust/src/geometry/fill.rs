// SPDX-License-Identifier: MIT
//! Polygons filled and one-pixel lines drawn on a picture of one bit a pixel, with the pixels the game's painter gives
//! them (its silhouettes are painted so, with no smoothing). Ours, written from that painter's behavior alone: no
//! source of it, and none of any port of it, was read. The rules below were found by asking a painter held to the
//! game's for pictures of chosen shapes. packages/core-rs/test/fill.test.ts compares 10,000 shapes with stored
//! pictures of that painter's, and a few with the game's own.
//!
//! x goes right and y down; pixel (x, y) covers [x, x + 1) by [y, y + 1), and its center is half a pixel in.
//!
//! **The fill.**
//! 1. Nothing is filled when a coordinate is not finite. (A rectangle with one border moved shows 2 and 4, to the last
//!    double.)
//! 2. Each corner is rounded to a 64th of a pixel, halves up: `floor(64 v + 0.5)`, in doubles.
//! 3. An edge counts in the rows whose center it passes: below its upper end and not below its lower end. A flat edge
//!    counts in none.
//! 4. In such a row the edge has a place, and the pixels whose center is at or left of the place lie left of it. The
//!    polygon has the pixels that lie left of an odd number of edges (or, by the winding rule, of edges whose downs and
//!    ups don't cancel). So a border on a pixel's center leaves the pixel out at the left and at the top, and has it at
//!    the right and at the bottom.
//! 5. The place goes by a slope cut to a 65536th of a pixel a row, toward zero: `trunc(65536 dx / dy)`. The place is
//!    the upper end plus the slope times the way down, that product cut downward. (Triangles on whole pixels, whose
//!    edges go exactly through centers, tell this from the exact edge, from a rounded slope and from other scales.)
//! 6. A slope that 32 bits don't hold, 32768 pixels a row or more, counts as -32768, whichever way it goes. The place
//!    in the edge's first row is then kept to 32 bits, so far left of the picture it comes round to the right.
//! 7. An edge that has begun right of the last column's center and goes left keeps that column a little too long: until
//!    the row number, counted from the edge's first row in the picture, is past the way to that center divided by the
//!    slope, cut to a 65536th of a row, and one 65536th more. (An edge that comes within that of the last center shows
//!    it, and the same edge on a picture one column wider doesn't.)
//! 8. A polygon more than 32767 wide or high, or with a corner past 32767, is cut to the picture first, in doubles and
//!    before the rounding: at the left, the right, the top, then the bottom, all of its edges each time. An edge from
//!    p to q is cut at `p + (side - p) * (q' - p') / (q - p)`. (Polygons whose cut points lie within a rounding error
//!    of half a 64th tell the order and the formula from every other one tried.)
//!
//! **The pen.** A path of one or two lines (the game strokes a triangle's first two sides).
//! 1. Each point is cut to a 64th of a pixel, toward zero. A line between equal points is left out.
//! 2. A line runs along the axis it covers more of, x when equal, and draws one pixel in each column (or row) of it.
//!    The slope across is cut to 16 binary places, toward zero. A line whose slope is 0 or more is taken at the pixels'
//!    centers, a falling one half a pixel earlier (`place`).
//! 3. At an end of the path the line has a cap: the pixel its point is in is drawn. At a joint a line has only the
//!    pixels whose center it reaches: the pixel of the joint goes to one line, to the other, or to neither.
//! 4. What a line does after another depends on the last pixel drawn: `Pen::line` has it, rule by rule.
//!
//! **What is not the same,** both far outside what a design can hold (a silhouette is refused past 1600 m, and when a
//! number is not finite): a fill whose cut points overflow a double (corners some 1e154 pixels apart) paints nothing
//! here, and so does a pen that meets a number that is not finite or lies 2^25 pixels out or more.

/// A picture of one bit a pixel: pixel `x` of row `y` is bit `x % 64` of word `x / 64` of the row, and a row starts a
/// new word. The bits past `w` are always 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bits {
    pub w: u32,
    pub h: u32,
    pub words: Box<[u64]>,
}

impl Bits {
    /// A picture with no pixel set.
    pub fn new(w: u32, h: u32) -> Bits {
        Bits { w, h, words: vec![0; w.div_ceil(64) as usize * h as usize].into() }
    }

    /// The words of a row.
    #[inline(always)]
    pub fn stride(&self) -> usize {
        self.w.div_ceil(64) as usize
    }

    /// Whether a pixel is set; false outside the picture.
    #[inline]
    pub fn get(&self, x: u32, y: u32) -> bool {
        x < self.w && y < self.h && self.words[y as usize * self.stride() + (x / 64) as usize] >> (x % 64) & 1 == 1
    }

    /// Sets a pixel; nothing outside the picture.
    #[inline(always)]
    fn set(&mut self, x: i64, y: i64) {
        if (0..i64::from(self.w)).contains(&x) && (0..i64::from(self.h)).contains(&y) {
            let at = y as usize * self.stride() + (x / 64) as usize;
            self.words[at] |= 1 << (x % 64);
        }
    }
}

/// Sets the pixels from `from` up to `to`, without it, in a row's words.
#[inline(always)]
fn span(row: &mut [u64], from: u32, to: u32) {
    if from >= to {
        return;
    }
    let (first, last) = ((from / 64) as usize, ((to - 1) / 64) as usize);
    let (head, tail) = (!0u64 << (from % 64), !0u64 >> (63 - (to - 1) % 64));
    let row = &mut row[first..=last];
    if let [one] = row {
        *one |= head & tail;
    } else if let [a, between @ .., b] = row {
        *a |= head;
        for word in between {
            *word = !0;
        }
        *b |= tail;
    }
}

/// How a polygon that crosses itself is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    OddEven,
    Winding,
}

/// Past this width, height or coordinate a polygon is cut to the picture first (fill rule 8).
const REACH: f64 = 32767.0;

/// An edge on its way down the rows.
#[derive(Clone, Copy)]
struct Edge {
    /// The next row, and the one after the last.
    row: u32,
    end: u32,
    /// How many of the next rows lie wholly left of it (fill rule 7).
    whole: u32,
    /// Its place in the next row, less half a pixel, in 65536ths of a pixel; and what it moves by a row.
    x: i64,
    slope: i32,
    /// 1 when it goes down from its first corner to its second, else -1.
    way: i32,
}

const NO_EDGE: Edge = Edge { row: 0, end: 0, whole: 0, x: 0, slope: 0, way: 0 };

impl Edge {
    /// Makes it the edge between two corners in 64ths of a pixel; false when that counts in no row of the picture.
    #[inline(always)]
    fn set(&mut self, a: [i64; 2], c: [i64; 2], w: u32, h: u32) -> bool {
        let (up, low, way) = if a[1] < c[1] { (a, c, 1) } else { (c, a, -1) };
        // The rows whose center y + 32 / 64 has up < center <= low.
        let row = ((up[1] + 32) >> 6).max(0);
        let end = ((low[1] + 32) >> 6).min(i64::from(h));
        if row >= end {
            return false;
        }
        // In doubles, which is quicker: a quotient that is no whole number is at least 1 / dy from one, and the
        // rounding error is far less (dx has 27 bits at most, so the quotient's error is under 2^-9 / dy).
        let slope = ((low[0] - up[0]) as f64 * 65536.0 / (low[1] - up[1]) as f64).trunc();
        let slope = if (-2_147_483_648.0..2_147_483_648.0).contains(&slope) { slope as i32 } else { i32::MIN };
        let place = (up[0] << 10) + ((i64::from(slope) * (64 * row + 32 - up[1])) >> 6);
        let past = place - 32768 - (i64::from(w) - 1) * 65536;
        let rows = end - row;
        let (x, whole) = if past < 0 {
            (i64::from(place as i32), 0)
        } else if slope < 0 {
            (place, rows.min((((past << 16) / -i64::from(slope) + 1) >> 16) + 1))
        } else {
            (place, rows)
        };
        *self = Edge { row: row as u32, end: end as u32, whole: whole as u32, x: x - 32768, slope, way };
        true
    }

    /// How many pixels of its next row lie left of it; the row after is then the next.
    #[inline(always)]
    fn step(&mut self, w: u32) -> u32 {
        let x = self.x;
        self.x += i64::from(self.slope);
        if self.whole > 0 {
            self.whole -= 1;
            return w;
        }
        ((x >> 16) + 1).clamp(0, i64::from(w)) as u32
    }
}

/// Sets the pixels of `out` that the polygon covers (see the top of the file). It is closed from its last corner to its
/// first. The pixels it doesn't cover stay as they are.
pub fn fill_polygon(pts: &[[f64; 2]], rule: FillRule, out: &mut Bits) {
    if out.w == 0 || out.h == 0 || pts.len() < 3 {
        return;
    }
    // What a design gives: finite, and nowhere near the reach. The rest is looked at with more care.
    if pts.iter().all(|p| p[0].abs() < REACH / 2.0 && p[1].abs() < REACH / 2.0) {
        return fill_edges(pts, rule, out);
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let mut finite = true;
    for p in pts {
        for a in 0..2 {
            finite &= p[a].is_finite();
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    if !finite {
        return;
    }
    if hi[0] - lo[0] > REACH || hi[1] - lo[1] > REACH || hi[0] > REACH || hi[1] > REACH {
        let cut = cut_to(pts, f64::from(out.w), f64::from(out.h));
        if cut.iter().all(|p| p[0].is_finite() && p[1].is_finite()) {
            fill_edges(&cut, rule, out);
        }
    } else {
        fill_edges(pts, rule, out);
    }
}

/// The polygon cut to the picture (fill rule 8).
fn cut_to(pts: &[[f64; 2]], w: f64, h: f64) -> Vec<[f64; 2]> {
    let mut from = pts.to_vec();
    let mut to = Vec::with_capacity(pts.len() + 4);
    for (axis, side, below) in [(0, 0.0, false), (0, w, true), (1, 0.0, false), (1, h, true)] {
        let keeps = |p: &[f64; 2]| if below { p[axis] <= side } else { p[axis] >= side };
        for (i, p) in from.iter().enumerate() {
            let q = &from[if i + 1 == from.len() { 0 } else { i + 1 }];
            if keeps(p) {
                to.push(*p);
            }
            if keeps(p) != keeps(q) {
                let other = 1 - axis;
                let mut at = [side; 2];
                at[other] = p[other] + (side - p[axis]) * (q[other] - p[other]) / (q[axis] - p[axis]);
                to.push(at);
            }
        }
        std::mem::swap(&mut from, &mut to);
        to.clear();
    }
    from
}

/// Polygons of up to this many corners are filled with no memory taken: triangles and the wide pen's rectangles.
const FEW: usize = 4;

fn fill_edges(pts: &[[f64; 2]], rule: FillRule, out: &mut Bits) {
    let round = |p: &[f64; 2]| [(p[0] * 64.0 + 0.5).floor() as i64, (p[1] * 64.0 + 0.5).floor() as i64];
    if pts.len() <= FEW {
        let mut corners = [[0; 2]; FEW];
        for (k, p) in pts.iter().enumerate() {
            corners[k] = round(p);
        }
        fill_corners(&corners[..pts.len()], &mut [NO_EDGE; FEW], &mut [(0, 0); FEW], rule, out);
    } else {
        let corners: Vec<[i64; 2]> = pts.iter().map(round).collect();
        fill_corners(&corners, &mut vec![NO_EDGE; pts.len()], &mut vec![(0, 0); pts.len()], rule, out);
    }
}

/// Fills the polygon with these corners, in 64ths of a pixel. `edges` and `at` have room for one of each corner.
fn fill_corners(corners: &[[i64; 2]], edges: &mut [Edge], at: &mut [(u32, i32)], rule: FillRule, out: &mut Bits) {
    let (w, h) = (out.w, out.h);
    let Some(mut a) = corners.last() else { return };
    let (mut top, mut low) = (a[1], a[1]);
    for c in corners {
        top = top.min(c[1]);
        low = low.max(c[1]);
    }
    // No row's center lies between the highest corner and the lowest, or none of the picture's.
    if (low + 32) >> 6 <= ((top + 32) >> 6).max(0) || (top + 32) >> 6 >= i64::from(h) {
        return;
    }
    let mut n = 0;
    // How often the edges turn from down to up or back, from each to the next and from the last to the first.
    let mut turns = 0;
    for c in corners {
        if edges[n].set(*a, *c, w, h) {
            turns += u32::from(n > 0 && edges[n - 1].way != edges[n].way);
            n += 1;
        }
        a = c;
    }
    let edges = &mut edges[..n];
    if turns == 0 {
        return;
    }
    turns += u32::from(edges[0].way != edges[n - 1].way);
    if turns == 2 { fill_sides(edges, out) } else { fill_rows(edges, at, rule, out) }
}

/// Fills a polygon that goes down once and up once (every triangle does): each row lies between two edges. `edges` are
/// in the order of the corners.
fn fill_sides(edges: &mut [Edge], out: &mut Bits) {
    let (n, stride) = (edges.len(), out.stride());
    // The first edge down comes after one up. From it the edges down follow one another, and from the one before it,
    // backward, the edges up do, both from the top row on.
    let Some(top) = (0..n).find(|&i| edges[i].way > 0 && edges[if i == 0 { n - 1 } else { i - 1 }].way < 0) else { return };
    let (mut i, mut j) = (top, if top == 0 { n - 1 } else { top - 1 });
    let mut row = edges[i].row;
    let (mut a, mut b) = (edges[i], edges[j]);
    loop {
        let end = a.end.min(b.end);
        between(&mut a, &mut b, &mut out.words[row as usize * stride..end as usize * stride], stride, out.w);
        row = end;
        if a.end == end {
            i = if i + 1 == n { 0 } else { i + 1 };
            if edges[i].way < 0 {
                return;
            }
            a = edges[i];
        }
        if b.end == end {
            j = if j == 0 { n - 1 } else { j - 1 };
            b = edges[j];
        }
    }
}

/// Fills rows between two edges.
#[inline(always)]
fn between(a: &mut Edge, b: &mut Edge, words: &mut [u64], stride: usize, w: u32) {
    // (Not `chunks_exact_mut`, which begins with a division: most shapes have a row or two.)
    let mut left = words;
    if a.whole | b.whole == 0 {
        // The usual case with less to look at in each row: nothing but the two places.
        let most = i64::from(w);
        let (mut p, mut q) = (a.x, b.x);
        while let Some((row, below)) = left.split_at_mut_checked(stride) {
            left = below;
            let (from, to) = (((p >> 16) + 1).clamp(0, most) as u32, ((q >> 16) + 1).clamp(0, most) as u32);
            span(row, from.min(to), from.max(to));
            p += i64::from(a.slope);
            q += i64::from(b.slope);
        }
        (a.x, b.x) = (p, q);
    } else {
        while let Some((row, below)) = left.split_at_mut_checked(stride) {
            left = below;
            let (p, q) = (a.step(w), b.step(w));
            span(row, p.min(q), p.max(q));
        }
    }
}

/// Fills between the edges, in bands of rows in which the same edges count. `at` has room for a place of each edge.
fn fill_rows(edges: &mut [Edge], at: &mut [(u32, i32)], rule: FillRule, out: &mut Bits) {
    let (w, stride) = (out.w, out.stride());
    edges.sort_unstable_by_key(|e| e.row);
    // edges[..live] count in this row, in no order; edges[next..] come later. Those that have ended lie between.
    let (mut live, mut next) = (0, 0);
    loop {
        if live == 0 && next == edges.len() {
            return;
        }
        let row = if live == 0 { edges[next].row } else { edges[0].row };
        while next < edges.len() && edges[next].row == row {
            edges.swap(live, next);
            live += 1;
            next += 1;
        }
        let mut end = if next < edges.len() { edges[next].row } else { u32::MAX };
        for e in &edges[..live] {
            end = end.min(e.end);
        }
        let words = &mut out.words[row as usize * stride..end as usize * stride];
        if let [a, b] = &mut edges[..live] {
            between(a, b, words, stride, w);
        } else {
            for words in words.chunks_exact_mut(stride) {
                let at = &mut at[..live];
                for (p, e) in at.iter_mut().zip(&mut edges[..live]) {
                    *p = (e.step(w), e.way);
                }
                at.sort_unstable_by_key(|p| p.0);
                let mut sum = 0;
                for i in 0..live {
                    // Between the places i and i + 1, `i + 1` edges are passed.
                    sum += at[i].1;
                    let within = if rule == FillRule::OddEven { i % 2 == 0 } else { sum != 0 };
                    if within && i + 1 < live {
                        span(words, at[i].0, at[i + 1].0);
                    }
                }
            }
        }
        // The band is done: each live edge's next row is `end`. Those that end there go.
        let mut i = 0;
        while i < live {
            edges[i].row = end;
            if edges[i].end == end {
                live -= 1;
                edges.swap(i, live);
            } else {
                i += 1;
            }
        }
    }
}

// ------------------------------------------------------------------ the pen

/// A slope under this, a quarter of a pixel a pixel, is flat: between two flat lines a corner is filled in.
const FLAT: i64 = 16384;

/// A line of a path, in 64ths of a pixel.
#[derive(Clone, Copy)]
struct Line {
    from: [i64; 2],
    to: [i64; 2],
    /// The axis it runs along (0 for x), the way it runs (1 or -1), and its slope across in 65536ths.
    axis: usize,
    way: i64,
    slope: i64,
    /// Whether its ends are the path's.
    starts: bool,
    ends: bool,
}

impl Line {
    fn new(from: [i64; 2], to: [i64; 2], starts: bool, ends: bool) -> Option<Line> {
        let d = [to[0] - from[0], to[1] - from[1]];
        if d == [0, 0] {
            return None;
        }
        let axis = usize::from(d[0].abs() < d[1].abs());
        // (In doubles, as an edge's: the quotient is 65536 at most.)
        let slope = (d[1 - axis] as f64 * 65536.0 / d[axis] as f64) as i64;
        Some(Line { from, to, axis, way: d[axis].signum(), slope, starts, ends })
    }

    /// The first pixel along the axis: the one the point is in, or with no cap the first whose center lies ahead.
    fn first(&self, cap: bool) -> i64 {
        let v = self.from[self.axis];
        let ahead = if self.way > 0 { v & 63 < 32 } else { v & 63 >= 32 };
        (v >> 6) + if cap || ahead { 0 } else { self.way }
    }

    /// The last pixel along the axis, the same way.
    fn last(&self, cap: bool) -> i64 {
        let v = self.to[self.axis];
        let reached = if self.way > 0 { v & 63 >= 32 } else { v & 63 < 32 };
        (v >> 6) - if cap || reached { 0 } else { self.way }
    }

    /// Its place across at the pixels along it: `(m, y)` gives `y + (n - m) * slope` at pixel n, in 65536ths. A cap at the
    /// lower end puts that end half a pixel back, and half the slope with it, cut down: only the last place tells.
    fn place(&self, cap_low: bool) -> (i64, i64) {
        let low = if self.way > 0 { self.from } else { self.to };
        let (along, across) = (low[self.axis], low[1 - self.axis]);
        let ahead = if self.slope < 0 { 0 } else { 32 } - (along & 63);
        let to_there = if cap_low { ((self.slope * (ahead + 32)) >> 6) - (self.slope >> 1) } else { (self.slope * ahead) >> 6 };
        (along >> 6, (across << 10) + to_there)
    }

    /// The pixel at `n` along it.
    fn pixel(&self, (m, y): (i64, i64), n: i64) -> [i64; 2] {
        let across = (y + (n - m) * self.slope) >> 16;
        if self.axis == 0 { [n, across] } else { [across, n] }
    }
}

/// What the pen knows when it begins a line: the line it drew before and the last pixel of it.
struct Pen<'a> {
    before: Option<(Line, [i64; 2])>,
    out: &'a mut Bits,
}

impl Pen<'_> {
    /// Draws a line after what is drawn already.
    fn line(&mut self, l: &Line) {
        // Going straight back gives the start a cap, as the path's own ends have.
        let back = matches!(&self.before, Some((b, _)) if b.axis == l.axis && b.way != l.way);
        let cap = l.starts || back;
        let place = l.place(if l.way > 0 { cap } else { l.ends });
        let (mut first, mut last) = (l.first(cap), l.last(l.ends));
        let mut end = None;
        if let Some((b, at)) = &self.before {
            // Back to the right (or down), over the last pixel drawn: that one is not drawn again.
            if back && l.way > 0 && first == at[l.axis] - 1 {
                first += 1;
            }
            // To the left (or up), the path's last pixel is left out when it is the very next one along.
            if l.ends && l.way < 0 && last == at[l.axis] - 1 {
                last += 1;
            }
            match (last - first) * l.way + 1 {
                0 => return,
                n if n < 0 => {
                    // The two rules above have gone past "no pixel": the lower one is drawn.
                    first = first.max(last);
                    last = first;
                }
                _ => {
                    let p = l.pixel(place, first);
                    let (dx, dy) = ((p[0] - at[0]).abs(), (p[1] - at[1]).abs());
                    let corner = dx == 1 && dy == 1 && b.slope.abs() < FLAT && l.slope.abs() < FLAT;
                    if (b.axis != l.axis || back) && (dx > 1 || dy > 1 || corner) {
                        // A turn that leaves a gap, or steps over the corner between two flat lines: a pixel earlier.
                        first -= l.way;
                    } else if p == *at {
                        // It begins on the last pixel drawn. When that is all of it, one more is drawn to the right
                        // (or down), and the pen counts as being where it was; else the pixel is not drawn again.
                        if first != last {
                            first += l.way;
                        } else if l.way > 0 {
                            last += 1;
                            end = Some(p);
                        }
                    }
                }
            }
        } else if (last - first) * l.way < 0 {
            return;
        }
        self.draw(l, place, first.min(last), first.max(last));
        self.before = Some((*l, end.unwrap_or_else(|| l.pixel(place, last))));
    }

    /// Sets the line's pixels from `lo` to `hi` along it.
    fn draw(&mut self, l: &Line, (m, y): (i64, i64), lo: i64, hi: i64) {
        let (w, h, stride) = (i64::from(self.out.w), i64::from(self.out.h), self.out.stride());
        let (long, wide) = if l.axis == 0 { (w, h) } else { (h, w) };
        let (lo, hi) = (lo.max(0), hi.min(long - 1));
        if lo > hi {
            return;
        }
        let mut across = y + (lo - m) * l.slope;
        let within = |a: i64| (0..wide).contains(&(a >> 16));
        if !within(across) || !within(across + (hi - lo) * l.slope) {
            // It crosses a side of the picture, or lies outside.
            for n in lo..=hi {
                let [x, y] = if l.axis == 0 { [n, across >> 16] } else { [across >> 16, n] };
                self.out.set(x, y);
                across += l.slope;
            }
        } else if l.axis == 0 {
            // Along a row, the pixels of one word are set at once.
            let (mut word, mut bits) = ((across >> 16) as usize * stride + (lo / 64) as usize, 0);
            for n in lo..=hi {
                let at = (across >> 16) as usize * stride + (n / 64) as usize;
                if at != word {
                    self.out.words[word] |= bits;
                    (word, bits) = (at, 0);
                }
                bits |= 1u64 << (n % 64);
                across += l.slope;
            }
            self.out.words[word] |= bits;
        } else {
            for row in self.out.words[lo as usize * stride..(hi + 1) as usize * stride].chunks_exact_mut(stride) {
                let x = across >> 16;
                row[(x / 64) as usize] |= 1 << (x % 64);
                across += l.slope;
            }
        }
    }
}

/// Sets the pixels of `out` that the one-pixel pen covers along the line. (Not enough for a path: the pixels of two
/// lines that meet are not those of the two drawn apart. See `stroke_cosmetic_path`.)
pub fn stroke_cosmetic(from: [f64; 2], to: [f64; 2], out: &mut Bits) {
    stroke(&[from, to], out);
}

/// Sets the pixels of `out` that the one-pixel pen covers from the first point to the second and on to the third: how
/// the game strokes a triangle, whose third side it leaves out. A path that ends exactly where it began is closed, and
/// has no caps. (Of longer paths nothing is asked, and some of those with parts under a pixel long would differ.)
pub fn stroke_cosmetic_path(pts: &[[f64; 2]; 3], out: &mut Bits) {
    stroke(pts, out);
}

fn stroke(pts: &[[f64; 2]], out: &mut Bits) {
    // 64 times this is what 32 bits hold. (By number and not `flatten`, which is a call a number across codegen units.)
    if out.w == 0 || out.h == 0 || !pts.iter().all(|p| p[0].abs() < 33_554_432.0 && p[1].abs() < 33_554_432.0) {
        return;
    }
    let cut = |p: &[f64; 2]| [(p[0] * 64.0) as i64, (p[1] * 64.0) as i64];
    let n = pts.len() - 1;
    let closed = n > 1 && pts[0][0] == pts[n][0] && pts[0][1] == pts[n][1];
    let line = |i: usize| Line::new(cut(&pts[i]), cut(&pts[i + 1]), i == 0 && !closed, i + 1 == n && !closed);
    let mut pen = Pen { before: None, out };
    if closed {
        // The first line of a closed path comes after its last one, by where that would end.
        let l = (0..n).rev().find_map(line);
        pen.before = l.and_then(|l| {
            let (first, last) = (l.first(false), l.last(false));
            ((last - first) * l.way >= 0).then(|| (l, l.pixel(l.place(false), last)))
        });
    }
    for l in (0..n).filter_map(line) {
        pen.line(&l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(out: &Bits) -> Vec<String> {
        (0..out.h).map(|y| (0..out.w).map(|x| if out.get(x, y) { '#' } else { '.' }).collect()).collect()
    }
    fn fill(w: u32, h: u32, pts: &[[f64; 2]], rule: FillRule) -> Bits {
        let mut out = Bits::new(w, h);
        fill_polygon(pts, rule, &mut out);
        out
    }

    #[test]
    fn spans_cross_words() {
        for (from, to) in [(0, 0), (0, 1), (63, 64), (63, 65), (64, 64), (5, 200), (0, 256), (128, 192), (70, 71), (255, 256)] {
            let mut out = Bits::new(256, 1);
            span(&mut out.words, from, to);
            for x in 0..256 {
                assert_eq!(out.get(x, 0), (from..to).contains(&x), "{from}..{to} at {x}");
            }
        }
    }

    #[test]
    fn a_star_has_its_middle_by_the_winding_rule_alone() {
        let star = [[6.0, 0.0], [9.0, 8.0], [1.0, 3.0], [11.0, 3.0], [3.0, 8.0]];
        let odd = ["............", ".....##.....", ".....##.....", "..###..###..", "...#....#...", "....#..#....", "....#..#....", "...#....#..."];
        let all = ["............", ".....##.....", ".....##.....", "..########..", "...######...", "....####....", "....#..#....", "...#....#..."];
        assert_eq!(drawn(&fill(12, 8, &star, FillRule::OddEven)), odd);
        assert_eq!(drawn(&fill(12, 8, &star, FillRule::Winding)), all);
    }

    #[test]
    fn the_winding_rule_on_a_polygon_that_is_cut() {
        // Twice round the same way is in, there and back is not; the far corners bring the cut in.
        let far = 1e6;
        let twice = [[-far, -far], [far, -far], [far, far], [-far, far], [-far, -far], [far, -far], [far, far], [-far, far]];
        assert_eq!(fill(70, 3, &twice, FillRule::OddEven), Bits::new(70, 3));
        assert!((0..70).all(|x| fill(70, 3, &twice, FillRule::Winding).get(x, 1)));
        let back = [[-far, -far], [far, -far], [far, far], [-far, far], [-far, -far], [-far, far], [far, far], [far, -far]];
        assert_eq!(fill(70, 3, &back, FillRule::Winding), Bits::new(70, 3));
    }

    #[test]
    fn nothing_past_the_width_and_what_is_set_stays() {
        let mut out = fill(70, 2, &[[-5.0, -5.0], [90.0, -5.0], [90.0, 9.0], [-5.0, 9.0]], FillRule::OddEven);
        assert_eq!(&*out.words, &[!0, 0x3f, !0, 0x3f]);
        fill_polygon(&[[3.0, 0.0], [5.0, 0.0], [5.0, 2.0]], FillRule::OddEven, &mut out);
        stroke_cosmetic([-3.0, 0.5], [99.0, 1.5], &mut out);
        assert_eq!(&*out.words, &[!0, 0x3f, !0, 0x3f]);
    }

    #[test]
    fn numbers_no_design_holds_paint_nothing_and_stop_nothing() {
        let huge = f64::MAX;
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, huge, -huge, 1e200, 33_554_432.0] {
            for at in 0..6 {
                let mut p = [[1.0, 1.0], [30.0, 2.0], [9.0, 12.0]];
                p[at / 2][at % 2] = v;
                let mut out = Bits::new(40, 24);
                stroke_cosmetic_path(&p, &mut out);
                stroke_cosmetic(p[0], p[1], &mut out);
                assert!(at > 3 || out == Bits::new(40, 24), "{v} at {at}");
                fill_polygon(&p, FillRule::Winding, &mut out);
            }
        }
        let mut none = Bits::new(0, 5);
        fill_polygon(&[[0.0, 0.0], [9.0, 0.0], [9.0, 9.0]], FillRule::OddEven, &mut none);
        stroke_cosmetic([0.0, 0.0], [9.0, 9.0], &mut none);
        assert!(none.words.is_empty());
    }
}

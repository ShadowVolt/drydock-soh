// SPDX-License-Identifier: MIT
//! A column: one value a corner, never changed once made. How it holds its values is private to this file, so that
//! can change here alone (data-layout.md, section 2): every read goes through a view, every write through `map`, `set`
//! or a builder, and no slice gets out.
//!
//! What code outside this file can do with one:
//! ```
//! use drydock_core::mesh::{Col, V3};
//! fn first(c: &Col<V3>) -> Option<&V3> { c.view().iter().next() }
//! fn lifted(c: &Col<V3>) -> Col<V3> { c.map(|p| [p[0], p[1], p[2] + 1.0]) }
//! ```
//! It can't reach the values as a slice, through the column, its view or an iterator, nor make a column of its own:
//! ```compile_fail,E0616
//! fn f(c: &drydock_core::mesh::Col<drydock_core::mesh::V3>) -> &[drydock_core::mesh::V3] { &c.0 }
//! ```
//! ```compile_fail,E0616
//! fn f<'a>(c: drydock_core::mesh::ColView<'a, drydock_core::mesh::V3>) -> &'a [drydock_core::mesh::V3] { c.0 }
//! ```
//! ```compile_fail,E0599
//! fn f(c: &drydock_core::mesh::Col<drydock_core::mesh::V3>) -> &[drydock_core::mesh::V3] { c.view().iter().as_slice() }
//! ```
//! ```compile_fail,E0608
//! fn f(c: &drydock_core::mesh::Col<drydock_core::mesh::V3>) -> &[drydock_core::mesh::V3] { &c[..] }
//! ```
//! ```compile_fail,E0423
//! fn f(v: Vec<drydock_core::mesh::V3>) -> drydock_core::mesh::Col<drydock_core::mesh::V3> { drydock_core::mesh::Col(v.into()) }
//! ```

use crate::boundary::Fill;
use std::ops::Range;
use std::sync::Arc;

/// A position or a normal.
pub type V3 = [f64; 3];

mod sealed {
    pub trait Sealed {}
}

/// What a column may hold: `[f64; 3]`, `[f32; 2]` or `[f64; 2]`.
pub trait Val: Copy + 'static + sealed::Sealed {
    /// Equal bit for bit: -0 is not 0, and a NaN is itself.
    fn same_bits(&self, o: &Self) -> bool;
    /// From its own bytes in memory, as many as it takes.
    fn from_ne(bytes: &[u8]) -> Self;
}

macro_rules! val {
    ($($x:ty, $n:literal);*) => { $(
        impl sealed::Sealed for [$x; $n] {}
        impl Val for [$x; $n] {
            #[inline(always)]
            fn same_bits(&self, o: &Self) -> bool {
                let mut ok = true;
                for k in 0..$n {
                    ok &= self[k].to_bits() == o[k].to_bits();
                }
                ok
            }
            #[inline(always)]
            fn from_ne(bytes: &[u8]) -> Self {
                const W: usize = size_of::<$x>();
                std::array::from_fn(|k| <$x>::from_ne_bytes(std::array::from_fn(|i| bytes[k * W + i])))
            }
        }
    )* };
}
val!(f64, 3; f32, 2; f64, 2);

pub struct Col<T>(Arc<[T]>);

impl<T> Clone for Col<T> {
    fn clone(&self) -> Self {
        Col(self.0.clone())
    }
}

/// Whether two runs of one length are the same bit for bit: a block at a time without a branch, so it runs as wide as
/// the machine allows.
fn same_slices<T: Val>(a: &[T], b: &[T]) -> bool {
    a.chunks(64).zip(b.chunks(64)).all(|(a, b)| a.iter().zip(b).fold(true, |ok, (x, y)| ok & x.same_bits(y)))
}

impl<T: Val> Col<T> {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How a loop reads it: taken once, before the loop.
    #[inline]
    pub fn view(&self) -> ColView<'_, T> {
        ColView(&self.0)
    }

    /// Every value through a function of the value alone, never of the corner.
    pub fn map(&self, f: impl Fn(&T) -> T) -> Self {
        Col(self.0.iter().map(f).collect())
    }

    /// New values for some corners, by ascending corner; for none, this very column.
    pub fn set(&self, new: impl IntoIterator<Item = (u32, T)>) -> Self {
        let mut new = new.into_iter().peekable();
        if new.peek().is_none() {
            return self.clone();
        }
        let mut a: Arc<[T]> = Arc::from(&self.0[..]);
        if let Some(w) = Arc::get_mut(&mut a) {
            let mut next = 0;
            for (c, v) in new {
                assert!(c >= next, "corners out of order");
                next = c + 1;
                w[c as usize] = v;
            }
        }
        Col(a)
    }

    /// The same allocation.
    pub fn same(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }

    /// The same content, bit for bit.
    pub fn same_bits(&self, o: &Self) -> bool {
        self.same(o) || self.len() == o.len() && same_slices(&self.0, &o.0)
    }

    /// Whether these corners and as many of `o`'s from `at` on are the same bit for bit.
    pub fn same_run(&self, corners: Range<u32>, o: &Self, at: u32) -> bool {
        let n = corners.len();
        same_slices(&self.0[corners.start as usize..corners.end as usize], &o.0[at as usize..at as usize + n])
    }

    /// Where the values are and how many bytes they take: for boundary.rs, which sends them, and history.rs, which counts
    /// them.
    pub(crate) fn span(&self) -> (usize, u64) {
        (self.0.as_ptr() as usize, size_of_val(&self.0[..]) as u64)
    }

    /// A column another instance sent, as its values' own bytes; None when they are no whole number of values.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        bytes.len().is_multiple_of(size_of::<T>()).then(|| Col(bytes.chunks_exact(size_of::<T>()).map(T::from_ne).collect()))
    }
}

/// What differs between two columns of one length, as the XOR of their bits: it leads from either to the other. For
/// model/packed.rs.
pub(crate) struct Xor {
    /// For each 64 numbers with a change: which 64, and a mask.
    runs: Box<[(u32, u64)]>,
    vals: Box<[u64]>,
}

impl Xor {
    pub fn of(a: &Col<V3>, b: &Col<V3>) -> Xor {
        assert!(a.len() == b.len(), "columns of two lengths");
        let (mut runs, mut vals) = (vec![], vec![]);
        for (r, (x, y)) in a.0.as_flattened().chunks(64).zip(b.0.as_flattened().chunks(64)).enumerate() {
            let mut mask = 0u64;
            for (k, (x, y)) in x.iter().zip(y).enumerate() {
                let d = x.to_bits() ^ y.to_bits();
                if d != 0 {
                    mask |= 1 << k;
                    vals.push(d);
                }
            }
            if mask != 0 {
                runs.push((r as u32, mask));
            }
        }
        Xor { runs: runs.into(), vals: vals.into() }
    }

    /// The other side's column.
    pub fn on(&self, side: &Col<V3>) -> Col<V3> {
        let mut out: Arc<[V3]> = Arc::from(&side.0[..]);
        if let Some(w) = Arc::get_mut(&mut out) {
            let numbers = w.as_flattened_mut();
            let mut vals = self.vals.iter();
            for &(r, mut mask) in &self.runs {
                while mask != 0 {
                    let x = &mut numbers[r as usize * 64 + mask.trailing_zeros() as usize];
                    *x = f64::from_bits(x.to_bits() ^ vals.next().copied().unwrap_or(0));
                    mask &= mask - 1;
                }
            }
        }
        Col(out)
    }

    pub fn bytes(&self) -> u64 {
        self.spans().iter().map(|s| s.1).sum()
    }

    /// Its two allocations.
    pub fn spans(&self) -> [(usize, u64); 2] {
        [(self.runs.as_ptr() as usize, size_of_val(&self.runs[..]) as u64), (self.vals.as_ptr() as usize, size_of_val(&self.vals[..]) as u64)]
    }
}

/// A column being read. It hands out references, so a loop that reads x and y alone loads x and y alone.
pub struct ColView<'a, T>(&'a [T]);

impl<T> Clone for ColView<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for ColView<'_, T> {}

// `.map(|v| v)` hides the slice's own iterator, which has as_slice.
#[allow(clippy::map_identity)]
impl<'a, T: Val> ColView<'a, T> {
    #[inline(always)]
    pub fn at(self, corner: u32) -> &'a T {
        &self.0[corner as usize]
    }

    #[inline(always)]
    pub fn tri(self, t: u32) -> [&'a T; 3] {
        let s = &self.0[t as usize * 3..t as usize * 3 + 3];
        [&s[0], &s[1], &s[2]]
    }

    #[inline(always)]
    pub fn iter(self) -> impl ExactSizeIterator<Item = &'a T> + Clone {
        self.0.iter().map(|v| v)
    }

    #[inline(always)]
    pub fn iter_of(self, corners: Range<u32>) -> impl ExactSizeIterator<Item = &'a T> + Clone {
        self.0[corners.start as usize..corners.end as usize].iter().map(|v| v)
    }

    #[inline(always)]
    pub fn tris(self) -> impl ExactSizeIterator<Item = [&'a T; 3]> + Clone {
        self.0.as_chunks::<3>().0.iter().map(|[a, b, c]| [a, b, c])
    }

    #[inline(always)]
    pub fn tris_of(self, tris: Range<u32>) -> impl ExactSizeIterator<Item = [&'a T; 3]> + Clone {
        self.0[tris.start as usize * 3..tris.end as usize * 3].as_chunks::<3>().0.iter().map(|[a, b, c]| [a, b, c])
    }
}

/// A column being made, written straight into its last allocation when the count given at the start is right.
pub(super) struct ColBuild<T: Val>(Fill<T>);

impl<T: Val> ColBuild<T> {
    pub fn new(count: usize) -> Self {
        ColBuild(Fill::new(count))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    pub fn push(&mut self, v: T) {
        self.0.push(v);
    }

    pub fn extend(&mut self, c: &Col<T>, corners: Range<u32>) {
        self.0.extend_from_slice(&c.0[corners.start as usize..corners.end as usize]);
    }

    pub fn done(self) -> Col<T> {
        Col(self.0.done())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(n: usize) -> Col<V3> {
        let mut b = ColBuild::new(n / 2);
        for i in 0..n {
            b.push([i as f64, -0.0, f64::from_bits(0x7ff8_0000_0000_0000 | i as u64)]);
        }
        b.done()
    }

    #[test]
    fn a_view_reads_what_the_column_holds() {
        let c = col(30);
        let v = c.view();
        assert!(v.iter().enumerate().all(|(i, p)| p.same_bits(&c.0[i]) && v.at(i as u32).same_bits(p)) && v.iter().len() == 30);
        assert!(v.tris().enumerate().all(|(t, x)| (0..3).all(|k| std::ptr::eq(x[k], &c.0[t * 3 + k]) && std::ptr::eq(v.tri(t as u32)[k], x[k]))) && v.tris().len() == 10);
        assert!(v.tris_of(4..6).map(|t| t[0][0]).eq([12.0, 15.0]) && v.tris_of(3..3).len() == 0);
        assert!(v.iter_of(5..8).map(|p| p[0]).eq([5.0, 6.0, 7.0]));
    }

    #[test]
    fn writes_change_what_they_say_and_nothing_else() {
        let c = col(30);
        assert!(c.map(|p| *p).same_bits(&c) && !c.map(|p| *p).same(&c) && !c.map(|p| [p[0], 0.0, p[2]]).same_bits(&c));
        assert!(c.set([]).same(&c) && !c.same_bits(&col(29)));
        let s = c.set([(3, [9.0; 3]), (29, [8.0; 3])]);
        assert!(s.0.iter().enumerate().all(|(i, p)| match i {
            3 => *p == [9.0; 3],
            29 => *p == [8.0; 3],
            _ => p.same_bits(&c.0[i]),
        }));
    }

    #[test]
    fn a_column_goes_as_bytes_and_comes_back_and_runs_of_two_compare() {
        let c = col(130);
        let bytes: Vec<u8> = c.0.iter().flatten().flat_map(|x| x.to_ne_bytes()).collect();
        assert_eq!(c.span(), (c.0.as_ptr() as usize, bytes.len() as u64));
        assert!(Col::<V3>::read(&bytes).is_some_and(|d| d.same_bits(&c)));
        assert!(Col::<V3>::read(&bytes[1..]).is_none() && Col::<[f32; 2]>::read(&[]).is_some_and(|c| c.is_empty()));
        // The same run at another place, and one value in it off by a bit.
        let long = Col((0..10).map(|_| [7.0; 3]).chain(c.0.iter().copied()).collect());
        assert!(c.same_run(3..130, &long, 13) && c.same_run(5..5, &long, 0) && !c.same_run(3..130, &long, 12));
        let off = long.set([(139, [129.0, 0.0, f64::from_bits(0x7ff8_0000_0000_0000 | 129)])]);
        assert!(c.same_run(3..129, &off, 13) && !c.same_run(3..130, &off, 13));
    }

    #[test]
    #[should_panic(expected = "corners out of order")]
    fn set_wants_ascending_corners() {
        let _ = col(9).set([(3, [0.0; 3]), (2, [0.0; 3])]);
    }
}

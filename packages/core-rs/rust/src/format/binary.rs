// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Reader and writer for the big-endian QDataStream a design is packed in (format/binary.ts). AuDesign::Unpack streams
//! it at QDataStream::Qt_4_1 (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:476), where a float takes 4 bytes
//! and a double 8.
//!
//! A read that fails names the offset of the value that runs past the end, as the TypeScript reader does. Numbers move
//! as their bits: a NaN keeps every bit of it, where JavaScript makes a signaling one quiet.

use crate::format::errors::SohError;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Bytes kept as the file has them, shared and never changed.
pub type Bytes = Arc<[u8]>;
/// A QString's UTF-16 units, as QString holds them: lone surrogates and a leading U+FEFF are kept.
pub type QStr = Arc<[u16]>;

/// QColor as stored in a stream: the spec byte and five u16 components.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct QColor {
    pub spec: i8,
    pub a: u16,
    pub r: u16,
    pub g: u16,
    pub b: u16,
    pub pad: u16,
}

/// A QImage as the stream has it: its marker (any number but 0, which is no image) and the PNG after it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct QImage<'a> {
    pub marker: i32,
    pub png: &'a [u8],
}

const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
/// The length of a null QString or QByteArray.
const NULL: u32 = 0xffff_ffff;

/// What a refusal of a value cut off by the end of the data says: a number's or a block's, and a QString's.
const ENDS_EARLY: &str = "the data ends early";
const PAST_THE_END: &str = "runs past the end of the data";

/// Whether a refusal says only that the data ends too soon, so the same bytes with more after them might read.
pub fn is_cut_short(e: &SohError) -> bool {
    e.message.contains(ENDS_EARLY) || e.message.contains(PAST_THE_END)
}

/// A big-endian u32 at a place, when the bytes are there.
#[inline(always)]
pub fn u32_at(b: &[u8], p: usize) -> Option<u32> {
    b.get(p..)?.first_chunk::<4>().map(|x| u32::from_be_bytes(*x))
}

/// A reader over one buffer. What it gives borrows the buffer; what a design keeps is copied out of it once.
#[derive(Clone)]
pub struct Reader<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Reader<'a> {
        Reader { data, pos: 0 }
    }

    #[cold]
    fn short(&self) -> SohError {
        SohError::new(format!("{ENDS_EARLY}, at offset {}", self.pos))
    }

    /// The next `n` bytes.
    #[inline]
    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], SohError> {
        match self.data.get(self.pos..).and_then(|rest| rest.get(..n)) {
            Some(b) => {
                self.pos += n;
                Ok(b)
            }
            None => Err(self.short()),
        }
    }

    #[inline]
    fn array<const N: usize>(&mut self) -> Result<[u8; N], SohError> {
        match self.data.get(self.pos..).and_then(|rest| rest.first_chunk::<N>()) {
            Some(b) => {
                self.pos += N;
                Ok(*b)
            }
            None => Err(self.short()),
        }
    }

    pub fn skip(&mut self, n: usize) -> Result<(), SohError> {
        self.bytes(n).map(|_| ())
    }

    pub fn u8(&mut self) -> Result<u8, SohError> {
        self.array::<1>().map(|b| b[0])
    }
    pub fn i8(&mut self) -> Result<i8, SohError> {
        self.array().map(i8::from_be_bytes)
    }
    pub fn u16(&mut self) -> Result<u16, SohError> {
        self.array().map(u16::from_be_bytes)
    }
    pub fn i16(&mut self) -> Result<i16, SohError> {
        self.array().map(i16::from_be_bytes)
    }
    pub fn u32(&mut self) -> Result<u32, SohError> {
        self.array().map(u32::from_be_bytes)
    }
    pub fn i32(&mut self) -> Result<i32, SohError> {
        self.array().map(i32::from_be_bytes)
    }
    pub fn i64(&mut self) -> Result<i64, SohError> {
        self.array().map(i64::from_be_bytes)
    }
    pub fn f32(&mut self) -> Result<f32, SohError> {
        self.array().map(f32::from_be_bytes)
    }
    pub fn f64(&mut self) -> Result<f64, SohError> {
        self.array().map(f64::from_be_bytes)
    }

    /// The bytes read since `start`.
    pub fn since(&self, start: usize) -> &'a [u8] {
        &self.data[start..self.pos]
    }

    /// A QByteArray: a u32 length and the bytes; None for a null one.
    pub fn byte_array(&mut self) -> Result<Option<&'a [u8]>, SohError> {
        match self.u32()? {
            NULL => Ok(None),
            n => self.bytes(n as usize).map(Some),
        }
    }

    /// A QByteArray that can't be null: that length is then one past the end, like any other too large.
    pub fn held_byte_array(&mut self) -> Result<&'a [u8], SohError> {
        self.byte_array()?.ok_or_else(|| self.short())
    }

    pub fn qstring(&mut self) -> Result<Option<QStr>, SohError> {
        let n = self.u32()?;
        if n == NULL {
            return Ok(None);
        }
        let at = self.pos - 4;
        if !n.is_multiple_of(2) {
            return Err(SohError::new(format!("a QString of {n} bytes (an odd number) at offset {at}")));
        }
        if n as usize > self.data.len() - self.pos {
            return Err(SohError::new(format!("a QString of {n} bytes at offset {at} {PAST_THE_END}")));
        }
        Ok(Some(self.bytes(n as usize)?.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect()))
    }

    /// QImage: an i32 marker (0 for none), then a PNG in place, walked chunk by chunk to the end of its IEND.
    pub fn qimage(&mut self) -> Result<Option<QImage<'a>>, SohError> {
        let marker = self.i32()?;
        if marker == 0 {
            return Ok(None);
        }
        let start = self.pos;
        if self.bytes(8)? != PNG_SIGNATURE {
            return Err(SohError::new(format!("the QImage at offset {start} is not a PNG")));
        }
        loop {
            let len = self.u32()?;
            let kind = self.array::<4>()?;
            self.skip(len as usize)?;
            self.skip(4)?;
            if kind == *b"IEND" {
                return Ok(Some(QImage { marker, png: self.since(start) }));
            }
        }
    }

    pub fn qcolor(&mut self) -> Result<QColor, SohError> {
        Ok(QColor { spec: self.i8()?, a: self.u16()?, r: self.u16()?, g: self.u16()?, b: self.u16()?, pad: self.u16()? })
    }

    pub fn point(&mut self) -> Result<Vec3, SohError> {
        Ok([self.f64()?, self.f64()?, self.f64()?])
    }

    /// A matrix's bytes from its has-what byte on: nine doubles always and one more for each of the bits 0x01 to 0x40,
    /// or the one byte 0.
    pub fn matrix(&mut self) -> Result<&'a [u8], SohError> {
        let start = self.pos;
        let has = self.u8()?;
        if has != 0 {
            self.skip(8 * (9 + (has & 0x7f).count_ones() as usize))?;
        }
        Ok(self.since(start))
    }
}

/// A growing buffer the values go into. The value's type keeps it in range, where the TypeScript writer checks.
#[derive(Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Writer {
        Writer::default()
    }

    /// With room for `bytes`, for a caller that knows how many it writes.
    pub fn with_capacity(bytes: usize) -> Writer {
        Writer { buf: Vec::with_capacity(bytes) }
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub fn i8(&mut self, v: i8) {
        self.raw(&v.to_be_bytes());
    }
    pub fn u16(&mut self, v: u16) {
        self.raw(&v.to_be_bytes());
    }
    pub fn i16(&mut self, v: i16) {
        self.raw(&v.to_be_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.raw(&v.to_be_bytes());
    }
    pub fn i32(&mut self, v: i32) {
        self.raw(&v.to_be_bytes());
    }
    pub fn i64(&mut self, v: i64) {
        self.raw(&v.to_be_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.raw(&v.to_be_bytes());
    }
    pub fn f64(&mut self, v: f64) {
        self.raw(&v.to_be_bytes());
    }

    #[inline]
    pub fn raw(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }

    pub fn qstring(&mut self, s: Option<&[u16]>) {
        let Some(s) = s else { return self.u32(NULL) };
        self.u32(s.len() as u32 * 2);
        self.buf.extend(s.iter().flat_map(|x| x.to_be_bytes()));
    }

    pub fn qimage(&mut self, image: Option<QImage>) {
        match image {
            None => self.i32(0),
            Some(i) => {
                self.i32(i.marker);
                self.raw(i.png);
            }
        }
    }

    pub fn qcolor(&mut self, c: &QColor) {
        self.i8(c.spec);
        for v in [c.a, c.r, c.g, c.b, c.pad] {
            self.u16(v);
        }
    }

    pub fn point(&mut self, p: &Vec3) {
        p.iter().for_each(|&x| self.f64(x));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        [&(data.len() as u32).to_be_bytes()[..], kind, data, &[9; 4]].concat()
    }
    fn png() -> Vec<u8> {
        [&PNG_SIGNATURE[..], &chunk(b"IHDR", &[1; 13]), &chunk(b"IDAT", &[2; 5]), &chunk(b"IEND", &[])].concat()
    }
    fn said<T>(r: Result<T, SohError>) -> String {
        match r {
            Ok(_) => "it read".to_owned(),
            Err(e) => e.message,
        }
    }

    #[test]
    fn every_kind_is_big_endian_and_reads_back() {
        let mut w = Writer::new();
        w.u8(0xfe);
        w.i8(-2);
        w.u16(0x1234);
        w.i16(-2);
        w.u32(0x1234_5678);
        w.i32(-2);
        w.i64(-2);
        w.f32(1.5);
        w.f64(-0.0);
        w.point(&[1.0, 2.0, 3.0]);
        let c = QColor { spec: -1, a: 1, r: 2, g: 3, b: 0xffff, pad: 5 };
        w.qcolor(&c);
        assert_eq!(w.buf[..9], [0xfe, 0xfe, 0x12, 0x34, 0xff, 0xfe, 0x12, 0x34, 0x56]);
        assert_eq!(w.len(), 1 + 1 + 2 + 2 + 4 + 4 + 8 + 4 + 8 + 24 + 11);
        let mut r = Reader::new(&w.buf);
        assert_eq!((r.u8(), r.i8(), r.u16(), r.i16()), (Ok(0xfe), Ok(-2), Ok(0x1234), Ok(-2)));
        assert_eq!((r.u32(), r.i32(), r.i64(), r.f32()), (Ok(0x1234_5678), Ok(-2), Ok(-2), Ok(1.5)));
        assert_eq!(r.f64().map(f64::to_bits), Ok((-0.0f64).to_bits()));
        assert_eq!((r.point(), r.qcolor()), (Ok([1.0, 2.0, 3.0]), Ok(c)));
        assert_eq!(r.pos, w.len());
    }

    #[test]
    fn a_read_past_the_end_names_the_value_that_does_not_fit() {
        let b = [0u8; 20];
        let mut r = Reader::new(&b);
        // The third number of a point starts at 16.
        assert_eq!(said(r.point()), "the data ends early, at offset 16");
        assert_eq!(r.pos, 16);
        assert_eq!(said(r.bytes(usize::MAX)), "the data ends early, at offset 16");
        assert_eq!(r.u32(), Ok(0));
        assert_eq!(said(r.u8()), "the data ends early, at offset 20");
        assert_eq!(r.bytes(0), Ok(&[][..]));
        let mut past = Reader { data: &b, pos: 21 };
        assert_eq!(said(past.u8()), "the data ends early, at offset 21");
    }

    #[test]
    fn a_name_with_a_surrogate_pair_and_one_with_a_lone_surrogate_round_trip_byte_for_byte() {
        for units in [&[0x52u16, 0xd83d, 0xde80][..], &[0xd800, 0x41], &[0xdc00], &[0xfeff, 0x41], &[0, 0], &[]] {
            let mut w = Writer::new();
            w.qstring(Some(units));
            assert_eq!(w.buf[..4], (units.len() as u32 * 2).to_be_bytes());
            let read = Reader::new(&w.buf).qstring().unwrap().unwrap();
            assert_eq!(&read[..], units);
            let mut again = Writer::new();
            again.qstring(Some(&read));
            assert_eq!(again.buf, w.buf);
        }
        let mut w = Writer::new();
        w.qstring(None);
        assert_eq!(w.buf, [0xff; 4]);
        assert_eq!(Reader::new(&w.buf).qstring(), Ok(None));
    }

    #[test]
    fn a_string_with_an_odd_or_too_long_length_is_refused() {
        let b = [7, 0, 0, 0, 3, 0, 1, 2];
        assert_eq!(said(Reader { data: &b, pos: 1 }.qstring()), "a QString of 3 bytes (an odd number) at offset 1");
        let b = [0, 0, 0, 6, 0, 1, 0, 2];
        assert_eq!(said(Reader::new(&b).qstring()), "a QString of 6 bytes at offset 0 runs past the end of the data");
        let b = [0xff, 0xff, 0xff, 0xfe, 0, 1];
        assert_eq!(said(Reader::new(&b).qstring()), "a QString of 4294967294 bytes at offset 0 runs past the end of the data");
        assert_eq!(said(Reader::new(&b[..3]).qstring()), "the data ends early, at offset 0");
    }

    #[test]
    fn an_image_is_its_marker_and_the_png_to_the_end_of_iend() {
        for marker in [1, -5, 0x0102_0304] {
            let b = [&i32::to_be_bytes(marker)[..], &png(), &[42; 3]].concat();
            let mut r = Reader::new(&b);
            let i = r.qimage().unwrap().unwrap();
            assert_eq!((i.marker, i.png, r.pos), (marker, &png()[..], b.len() - 3));
            let mut w = Writer::new();
            w.qimage(Some(i));
            assert_eq!(w.buf, b[..b.len() - 3]);
        }
        assert_eq!(Reader::new(&[0, 0, 0, 0, 9]).qimage(), Ok(None));
        let mut w = Writer::new();
        w.qimage(None);
        assert_eq!(w.buf, [0; 4]);
    }

    #[test]
    fn an_image_that_is_no_whole_png_is_refused_where_it_breaks_off() {
        let b = [&[0, 0, 0, 1][..], &png()].concat();
        let mut other = b.clone();
        other[5] = 0;
        assert_eq!(said(Reader::new(&other).qimage()), "the QImage at offset 4 is not a PNG");
        assert_eq!(said(Reader::new(&b[..10]).qimage()), "the data ends early, at offset 4");
        for n in 12..b.len() {
            assert!(said(Reader::new(&b[..n]).qimage()).starts_with("the data ends early"), "cut at {n}");
        }
        // A chunk length past the end: the skip over its data is what fails.
        let mut long = b.clone();
        long[12] = 0xff;
        assert_eq!(said(Reader::new(&long).qimage()), "the data ends early, at offset 20");
    }

    #[test]
    fn a_matrix_has_nine_doubles_and_one_a_flag_or_a_lone_zero() {
        let b = [0u8; 200];
        assert_eq!(Reader::new(&b).matrix().map(<[u8]>::len), Ok(1));
        for (has, n) in [(0x80u8, 9), (0x01, 10), (0x41, 11), (0x7f, 16), (0xff, 16)] {
            let mut b = [0u8; 200];
            b[0] = has;
            let mut r = Reader::new(&b);
            assert_eq!(r.matrix().map(<[u8]>::len), Ok(1 + 8 * n));
            assert_eq!(r.pos, 1 + 8 * n);
        }
    }
}

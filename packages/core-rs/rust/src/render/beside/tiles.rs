// SPDX-License-Identifier: MIT
//! Finished pictures side by side in one, each with a title: a reference beside the ship, a part before and after a change.

use crate::format::errors::SohError;
use crate::geometry::picture::{read, Picture};
use crate::geometry::png_encode::encode_png;
use crate::render::labels::fit_text;
use crate::render::raster::{draw_text, fill_rect};
use crate::texture::font::TEXT_HEIGHT;
use crate::texture::image::area_resize;
use std::sync::Arc;

pub struct Tile {
    /// A PNG or JPEG.
    pub png: Arc<[u8]>,
    /// In a band above it, in capitals as a render's caption is; empty for none.
    pub title: String,
}

const MOST_HIGH: f64 = 1024.0;
/// The most the pictures and rules come to across: very wide pictures are all drawn lower.
const MOST_WIDE: f64 = 4000.0;
const RULE_PX: u32 = 2;
const RULE: [f64; 3] = [150.0, 155.0, 165.0];

/// The picture on `w` x `h` pixels, as RGB.
fn sized(p: &Picture, w: u32, h: u32) -> Result<Vec<u8>, SohError> {
    let rgb = |px: &[u8]| px.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    if (w, h) == (p.width, p.height) {
        return Ok(rgb(&p.pixels));
    }
    let mut at = |x: u32, y: u32| {
        let i = (y as usize * p.width as usize + x as usize) * 4;
        let c = |k: usize| f64::from(p.pixels[i + k]) / 255.0;
        [c(0), c(1), c(2), 1.0]
    };
    Ok(rgb(&area_resize(p.width, p.height, &mut at, f64::from(w), f64::from(h))?.data))
}

/// The pictures from left to right with a thin rule between, as a PNG. All are drawn as high as the highest, at most 1024 pixels, their shapes kept, under a band with their titles where one has any. Refused for fewer than 2 or more than 4,
/// and for one that can't be read.
pub fn side_by_side(tiles: &[Tile]) -> Result<Vec<u8>, SohError> {
    if !(2..=4).contains(&tiles.len()) {
        return Err(SohError::new("pictures side by side are 2 to 4"));
    }
    let pictures = tiles.iter().map(|t| read(&t.png)).collect::<Result<Vec<_>, _>>()?;
    let mut high = pictures.iter().map(|p| f64::from(p.height)).fold(1.0, f64::max).min(MOST_HIGH);
    let across: f64 = pictures.iter().map(|p| f64::from(p.width) / f64::from(p.height)).sum();
    high = high.min((MOST_WIDE / across).floor()).max(1.0);
    let h = high as u32;
    let scale = if h >= 600 { 2.0 } else { 1.0 };
    let band = if tiles.iter().any(|t| !t.title.is_empty()) { ((TEXT_HEIGHT + 6.0) * scale) as u32 } else { 0 };
    let all = h + band;
    let widths: Vec<u32> = pictures.iter().map(|p| (f64::from(p.width) * high / f64::from(p.height)).round().clamp(1.0, MOST_WIDE) as u32).collect();
    let w = widths.iter().sum::<u32>() + RULE_PX * (tiles.len() as u32 - 1);
    let mut img = vec![255u8; w as usize * all as usize * 3];
    let mut left = 0u32;
    for ((tile, picture), wide) in tiles.iter().zip(&pictures).zip(&widths) {
        if left > 0 {
            fill_rect(&mut img, w, all, f64::from(left), 0.0, f64::from(RULE_PX), f64::from(all), &RULE);
            left += RULE_PX;
        }
        let own = sized(picture, *wide, h)?;
        if let Some((title, scale)) = fit_text(&tile.title, f64::from(*wide) - 8.0 * scale, scale).filter(|t| !t.0.is_empty()) {
            draw_text(&mut img, w, all, f64::from(left) + 4.0 * scale, 3.0 * scale, &title, scale, &[20.0, 24.0, 32.0], None);
        }
        for (y, row) in own.chunks_exact(*wide as usize * 3).enumerate() {
            let at = ((y + band as usize) * w as usize + left as usize) * 3;
            img[at..at + row.len()].copy_from_slice(row);
        }
        left += wide;
    }
    encode_png(w, all, &img)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(w: u32, h: u32, color: [u8; 3]) -> Tile {
        let rgb: Vec<u8> = (0..w * h).flat_map(|_| color).collect();
        Tile { png: encode_png(w, h, &rgb).unwrap().into(), title: String::new() }
    }

    #[test]
    fn two_of_one_size_keep_their_pixels() {
        let out = read(&side_by_side(&[tile(10, 8, [200, 0, 0]), tile(10, 8, [0, 0, 200])]).unwrap()).unwrap();
        assert_eq!((out.width, out.height), (22, 8));
        assert_eq!(&out.pixels[..3], &[200, 0, 0]);
        assert_eq!(&out.pixels[21 * 4..21 * 4 + 3], &[0, 0, 200]);
    }

    #[test]
    fn a_title_covers_nothing_of_its_picture() {
        let own = |t: Tile| Tile { title: "Before".to_owned(), ..t };
        let out = read(&side_by_side(&[own(tile(60, 40, [200, 0, 0])), tile(60, 40, [0, 0, 200])]).unwrap()).unwrap();
        let red = out.pixels.as_chunks::<4>().0.iter().filter(|p| p[..3] == [200, 0, 0]).count();
        assert_eq!((red, out.height > 40), (60 * 40, true));
    }

    #[test]
    fn all_are_as_high_as_the_highest() {
        let out = read(&side_by_side(&[tile(20, 40, [9, 9, 9]), tile(30, 10, [50, 50, 50])]).unwrap()).unwrap();
        assert_eq!((out.width, out.height), (20 + 2 + 120, 40));
    }

    #[test]
    fn a_wrong_number_or_no_picture_is_refused() {
        assert!(side_by_side(&[tile(2, 2, [0; 3])]).is_err());
        assert!(side_by_side(&(0..5).map(|_| tile(2, 2, [0; 3])).collect::<Vec<_>>()).is_err());
        assert!(side_by_side(&[tile(2, 2, [0; 3]), Tile { png: vec![1, 2, 3].into(), title: String::new() }]).is_err());
    }
}

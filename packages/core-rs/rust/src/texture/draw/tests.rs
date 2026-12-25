// SPDX-License-Identifier: MIT
use super::*;
use crate::js::json::parse;
use crate::texture::noise::Noise;

fn drawn(json: &str) -> Image {
    draw(&read_picture(&parse(json).unwrap()).unwrap()).unwrap()
}

fn refused(json: &str) -> String {
    read_picture(&parse(json).unwrap()).err().expect("a refusal").message
}

fn at(i: &Image, x: usize, y: usize) -> [u8; 4] {
    i.data[(y * i.width as usize + x) * 4..][..4].try_into().unwrap()
}

/// The rows of noise are noise.rs's own noise.
#[test]
fn noise_is_the_cores_noise() {
    let f = Frame { w: 40, h: 24, wrap: [true, true] };
    let waves = fields::Waves::new(&f, 9, 3, [5.0 / 40.0, 3.0 / 24.0], [5, 3]);
    // At 8 pixels a blotch the third octave has 2 pixels a blotch, which is still drawn.
    let noise = Noise { seed: 9, octaves: 3, per: [5, 3, 0] };
    let mut row = vec![0.0; 40];
    for y in 0..24 {
        waves.row(y, false, &mut row);
        for (x, v) in row.iter().enumerate() {
            let want = noise.at([(x as f64 + 0.5) / 8.0, (y as f64 + 0.5) / 8.0, 0.0]);
            assert!((f64::from(*v) - want).abs() < 1e-4);
        }
    }
}

/// Threads one over, one under: at a crossing the set on top alternates both ways, across the border too.
#[test]
fn threads_cross_over_and_under() {
    let i = drawn(
        r#"{"width":32,"height":32,"steps":[{"kind":"fill","color":[0,0,0]},
        {"kind":"threads","show":"down","spacing":8,"width":6,"color":[255,0,0]},
        {"kind":"threads","show":"across","spacing":8,"width":6,"color":[0,255,0]}]}"#,
    );
    let red = |c: usize, r: usize| at(&i, c * 8 + 4, r * 8 + 4) == [255, 0, 0, 255];
    for r in 0..4 {
        for c in 0..4 {
            assert_eq!(red(c, r), (c + r) % 2 == 0);
            assert!(red(c, r) || at(&i, c * 8 + 4, r * 8 + 4) == [0, 255, 0, 255]);
        }
    }
    assert_eq!(at(&i, 0, 0), [0, 0, 0, 255]);
}

/// A shape over the border comes in on the other side, only where the picture repeats.
#[test]
fn shapes_come_round() {
    let one = |repeats: &str| drawn(&format!(r#"{{"width":20,"height":20,"repeats":{repeats},"steps":[{{"kind":"shape","shape":"box","size":[8,8],"at":[0,10],"color":[255,255,255]}}]}}"#));
    let (round, not) = (one("true"), one("false"));
    assert_eq!((at(&round, 2, 10)[3], at(&round, 17, 10)[3]), (255, 255));
    assert_eq!((at(&not, 2, 10)[3], at(&not, 17, 10)[3]), (255, 0));
}

/// A length in the wrong unit is refused, not worked at for minutes.
#[test]
fn a_blur_reaches_a_few_pictures_at_most() {
    let of = |kind: &str, by: &str| format!(r#"{{"width":16,"height":4,"steps":[{{"kind":"fill","color":[9,9,9]}},{{"kind":"{kind}","by":{by}{}}}]}}"#, if kind == "warp" { r#","size":8"# } else { "" });
    for kind in ["blur", "warp"] {
        assert!(refused(&of(kind, "1000000")).contains("at most 4 times the picture's longer side, 64 "), "{}", refused(&of(kind, "1000000")));
        assert!(refused(&of(kind, "[1,65]")).contains("at most"));
        read_picture(&parse(&of(kind, "64")).unwrap()).unwrap();
    }
}

/// A blur keeps the sum, in a picture that repeats, and a mask limits a step to where it is light.
#[test]
fn blur_and_mask() {
    let f = Frame { w: 30, h: 17, wrap: [true, true] };
    let mut g = vec![0.0; f.pixels()];
    g[100] = 1.0;
    filters::blur(&f, &mut g, [5.0, 3.0]);
    assert!((g.iter().sum::<f32>() - 1.0).abs() < 1e-3 && g[100] < 0.2);
    let i = drawn(
        r#"{"width":16,"height":4,"steps":[{"kind":"lines","name":"half","spacing":16,"width":8,"angle":90},
        {"kind":"fill","color":[9,9,9],"mask":{"step":"half","invert":true}}]}"#,
    );
    assert_eq!((at(&i, 8, 1)[3], at(&i, 0, 1)[3]), (0, 255));
}

#[test]
fn what_it_refuses() {
    let steps = |s: &str| refused(&format!(r#"{{"width":2048,"height":2048,"steps":[{s}]}}"#));
    assert!(steps(r#"{"kind":"noise","size":8}"#).contains("no color and no ramp"));
    assert!(steps(r#"{"kind":"fill","color":[1,2,3],"mask":"rust"}"#).contains("no step before this one"));
    assert!(steps(r#"{"kind":"gradient","from":[0,0],"to":[0,99],"color":[1,2,3]}"#).contains("seam"));
    let heavy = [r#"{"kind":"noise","size":64,"octaves":8,"color":[1,2,3]}"#; 40].join(",");
    assert!(steps(&heavy).contains("times the work"));
}

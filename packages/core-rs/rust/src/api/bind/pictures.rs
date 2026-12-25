// SPDX-License-Identifier: MIT
//! Pictures, colors and fonts for the bindings of the layers that draw. A picture goes over as its plain fields,
//! `{ width, height, data }`, with `wrap` when it is true: the oracle's own is an instance of a class, which the wire has no
//! kind for. The bundled fonts come from the harness's host (`harness.giveFile`).

use super::format::{field, float, int, list, map, raw, word, wrong, Res};
use crate::api::plain_out::Plain;
use crate::companion::Depth;
use crate::format::view::{bytes, num, object, text};
use crate::texture::font::FontChoice;
use crate::texture::generators::Generated;
use crate::texture::image::{Image, Rgba, RESIZE_SOURCE_LIMIT_PX};
use crate::wire::Value;

impl Plain for Rgba {
    fn out(&self) -> Value {
        Value::List(self.rgb.iter().chain(&self.a).map(|x| num(*x)).collect())
    }
    fn read(v: &Value) -> Res<Self> {
        match list(v)? {
            [r, g, b, a @ ..] if a.len() < 2 => Ok(Rgba { rgb: [float(r)?, float(g)?, float(b)?], a: a.first().map(float).transpose()? }),
            _ => wrong("a color"),
        }
    }
}
impl Plain for Image {
    fn out(&self) -> Value {
        let fields = [("width", num(self.width)), ("height", num(self.height)), ("data", bytes(&self.data))];
        object(fields.into_iter().chain(self.wrap.then_some(("wrap", Value::Bool(true)))))
    }
    fn read(v: &Value) -> Res<Self> {
        let m = map(v)?;
        let mut img = Image::new(float(field(m, "width"))?, float(field(m, "height"))?, Some(RESIZE_SOURCE_LIMIT_PX))?;
        let data = raw(field(m, "data"))?;
        if data.len() != img.data.len() {
            return wrong("a picture of its size");
        }
        img.data = data.to_vec();
        img.wrap = *field(m, "wrap") == Value::Bool(true);
        Ok(img)
    }
}
impl Plain for FontChoice {
    fn out(&self) -> Value {
        match self {
            FontChoice::Lcars => text("lcars"),
            FontChoice::Sans => text("sans"),
            FontChoice::Pixel => text("pixel"),
            FontChoice::Own(b) => bytes(b),
        }
    }
    fn read(v: &Value) -> Res<Self> {
        if let Value::Bytes(b) = v {
            return Ok(FontChoice::Own(b.clone()));
        }
        Ok(match word(v)? {
            "lcars" => FontChoice::Lcars,
            "sans" => FontChoice::Sans,
            "pixel" => FontChoice::Pixel,
            _ => return wrong("a font"),
        })
    }
}
impl Plain for Depth {
    fn out(&self) -> Value {
        match self {
            Depth::Auto => text("auto"),
            Depth::One => num(1u8),
            Depth::Eight => num(8u8),
            Depth::ThirtyTwo => num(32u8),
        }
    }
    fn read(v: &Value) -> Res<Self> {
        if let Value::Str(_) = v {
            return if word(v)? == "auto" { Ok(Depth::Auto) } else { wrong("a depth") };
        }
        Ok(match int::<u8>(v)? {
            1 => Depth::One,
            8 => Depth::Eight,
            32 => Depth::ThirtyTwo,
            _ => return wrong("a depth"),
        })
    }
}
impl Plain for Generated {
    fn out(&self) -> Value {
        object([("image", self.image.out()), ("tileFt", num(self.tile_ft))])
    }
    fn read(_: &Value) -> Res<Self> {
        wrong("something a function takes")
    }
}

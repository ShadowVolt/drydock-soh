// SPDX-License-Identifier: MIT
//! What the clouds are drawn by (preview/weather.rs, preview/cloud_noise.rs; PLANET.md there). Asked once a page by a thread that ends with the answer (worker/clouds-worker.ts); neither needs a run. And a globe's map (preview/globe_map.rs), by a thread of its own as well (worker/map-worker.ts).

use super::ops;
use crate::api::plain_out::plain;
use crate::format::errors::SohError;
use crate::ops::Ops;
use crate::preview::cloud_noise::{blue_noise, cloud_noise};
use crate::preview::globe_map::{globe_map, TALL, WIDE};
use crate::preview::weather::weather;
use crate::preview::world::ROLLED;
use crate::wire::Value;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "preview.weather" => weather_of,
        "preview.cloudNoise" => noises,
        "preview.globeMap" => map_of,
    );
}

/// `of`: a globe's place in `PreviewWorld.globes`.
pub struct WeatherAsk {
    pub of: u32,
}
/// `weather::WeatherMap`.
pub struct WeatherOut {
    pub wide: u32,
    pub tall: u32,
    pub logs: Arc<[f32]>,
    pub log_rh: f64,
    pub cloud_scale: f64,
    pub color: Vec<f64>,
    pub low: f64,
    pub lift: f64,
    pub runs: Vec<f64>,
}
pub struct NoisesOut {
    pub cloud: Arc<[u8]>,
    pub blue: Arc<[u8]>,
}
/// `globe_map`: RGBA, the northmost row first.
pub struct MapOut {
    pub w: u32,
    pub h: u32,
    pub px: Arc<[u8]>,
}
plain! {
    WeatherAsk { of }
    MapOut { w, h, px }
    WeatherOut { wide, tall, logs, log_rh, cloud_scale, color, low, lift, runs }
    NoisesOut { cloud, blue }
}

fn weather_of(a: WeatherAsk) -> Result<Option<WeatherOut>, SohError> {
    let of = ROLLED.get(a.of as usize).ok_or_else(|| SohError::arg(format!("there is no globe {}", a.of)))?;
    Ok(weather(of).map(|w| WeatherOut {
        wide: w.wide,
        tall: w.tall,
        logs: w.logs.into(),
        log_rh: w.log_rh.into(),
        cloud_scale: w.cloud_scale.into(),
        color: w.color.map(f64::from).into(),
        low: w.low.into(),
        lift: w.lift.into(),
        runs: w.runs.into(),
    }))
}

fn map_of(a: WeatherAsk) -> Result<MapOut, SohError> {
    let of = Some(a.of as usize).filter(|k| *k < ROLLED.len()).ok_or_else(|| SohError::arg(format!("there is no globe {}", a.of)))?;
    Ok(MapOut { w: WIDE as u32, h: TALL as u32, px: globe_map(of).into() })
}

fn noises(_: Value) -> Result<NoisesOut, SohError> {
    Ok(NoisesOut { cloud: cloud_noise().into(), blue: blue_noise().into() })
}

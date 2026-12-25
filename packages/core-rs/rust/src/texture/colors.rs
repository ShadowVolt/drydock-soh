// SPDX-License-Identifier: MIT
//! The design colors (job 1): setDesignColors(set, { repaint? }). Named colors that fills, texts and trim strips use by name, kept in
//! the companion's surface entry. Changing one with `repaint` changes everything that uses it in one step: the layers follow by name,
//! the faces painted in its old color are painted in the new one, and every sheet that shows it is committed. Without it, and before
//! one is deleted, what used it keeps the old color as its own, so nothing shown changes.

use crate::companion::surface_sheets::{unread_whole, Recipe};
use crate::companion::{LayerColor, LayerFill, PaintLayer, PaintStack, Rec, SurfaceEntry, Text, TextureSource};
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::given::{FacesOrAll, StateOrAll};
use crate::format::binary::QColor;
use crate::js::jsnum::is_js_whitespace;
use crate::js::json::{string_value, stringify, Map};
use crate::js::map::{JsMap, JsSet};
use crate::model::args::{field, is_int};
use crate::model::commands::AttrPatch;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::finish::{faces_where, FacesWhere, FinishPatch, SetFinish};
use crate::texture::paint::commit::CommitSheets;
use crate::texture::paint::flatten::layer_color_names;
use crate::texture::sheets::steps::Steps;
use crate::texture::surface_state::faces_by_slot;
use crate::texture::uv::{UvSelection, UvSelectionInclude};
use crate::wire::Value;
use std::sync::Arc;

pub fn register(makers: &mut Makers) {
    makers.own("setDesignColors", |a, _| {
        let set = read_set(&a.typed(0, "set")?)?;
        let repaint = read_options(a.typed_or_none::<Value>(1, "opts")?)?;
        Ok(Arc::new(SetDesignColors { set, repaint }))
    });
}

const WHAT: &str = "can't set the design colors";

fn refuse(why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{WHAT}: {why}. Nothing was changed."))
}

fn quoted(t: &Text) -> String {
    stringify(&string_value(&t.to_units()), None)
}

type Rgb8 = [u8; 3];

/// Each color to set by name, None to delete it.
fn read_set(v: &Value) -> Result<Vec<(Text, Option<Rgb8>)>, SohError> {
    let empty = || refuse("give the colors to set, { name: [r, g, b] }, or null to delete one");
    let Value::Obj(m) = v else { return Err(empty()) };
    let one = |k: &Text, v: &Value| {
        if k.to_units().len() > 80 || k.to_string().chars().all(is_js_whitespace) {
            return Err(refuse("a color's name is text of 1 to 80 characters"));
        }
        let rgb = || {
            let Value::List(l) = v else { return None };
            let [r, g, b] = &l[..] else { return None };
            let byte = |x: &Value| is_int(Some(x), 0.0, 255.0).map(|x| x as u8);
            Some([byte(r)?, byte(g)?, byte(b)?])
        };
        match v {
            Value::Null => Ok((k.clone(), None)),
            _ => rgb().map(|c| (k.clone(), Some(c))).ok_or_else(|| refuse(format_args!("{} is [r, g, b], whole numbers from 0 to 255, or null to delete it", quoted(k)))),
        }
    };
    let set = m.iter().map(|(k, v)| one(&Text::from(k.to_string().as_str()), v)).collect::<Result<Vec<_>, _>>()?;
    if set.is_empty() { Err(empty()) } else { Ok(set) }
}

fn read_options(v: Option<Value>) -> Result<bool, SohError> {
    let m = match v {
        None | Some(Value::Undef) => Map::new(),
        Some(Value::Obj(m)) => m,
        Some(_) => return Err(refuse("the options are { repaint? }")),
    };
    if let Some((k, _)) = m.iter().find(|(k, _)| k.to_string() != "repaint") {
        return Err(refuse(format_args!("the options have no field \"{k}\"; they are {{ repaint? }}")));
    }
    match field(&m, "repaint") {
        None => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(refuse("repaint is true or false")),
    }
}

/// `l` with every color it names among `was` made its own; None when it names none.
fn own_layer(l: &PaintLayer, was: &JsMap<String, Rgb8>) -> Option<PaintLayer> {
    if !layer_color_names(l).iter().any(|n| was.has(&n.to_string())) {
        return None;
    }
    let own = |c: &LayerColor| match c {
        LayerColor::Name(n) => was.get(&n.to_string()).map_or_else(|| c.clone(), |&[r, g, b]| LayerColor::Rgba([r, g, b, 255])),
        c => c.clone(),
    };
    let fill = l.fill.as_ref().map(|f| match f {
        LayerFill::Color(c) => LayerFill::Color(own(c)),
        LayerFill::Gradient(g) => {
            let mut g = g.clone();
            g.colors = [own(&g.colors[0]), own(&g.colors[1])];
            LayerFill::Gradient(g)
        }
    });
    let recipe = l.recipe.as_ref().map(|r: &Recipe| r.with_colors(&own));
    Some(PaintLayer { fill, recipe, ..l.clone() })
}

/// `entry` with every layer that names one of `was` given that color as its own.
fn keep_own(entry: &SurfaceEntry, was: &JsMap<String, Rgb8>) -> Option<Arc<Rec<Arc<PaintStack>>>> {
    let mut stacks = entry.stacks.as_deref()?.clone();
    let ids: Vec<Text> = stacks.iter().map(|(id, _)| id.clone()).collect();
    for id in ids {
        let Some(s) = stacks.get(&id).filter(|s| s.as_read.is_none()) else { continue };
        let changed: Vec<Option<PaintLayer>> = s.layers.iter().map(|l| own_layer(l, was)).collect();
        if changed.iter().any(Option::is_some) {
            let layers = s.layers.iter().zip(changed).map(|(l, new)| new.unwrap_or_else(|| l.clone())).collect();
            let next = Arc::new(PaintStack { layers, ..(**s).clone() });
            stacks.insert(id, next);
        }
    }
    Some(Arc::new(stacks))
}

struct SetDesignColors {
    set: Vec<(Text, Option<Rgb8>)>,
    repaint: bool,
}

impl Op for SetDesignColors {
    fn label(&self) -> String {
        "Set design colors".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if unread_whole(before.companion(), "colors").is_some() {
            return Err(refuse("the companion file holds design colors this version of Drydock can't read, and new ones would take their place"));
        }
        let mut steps = Steps::begin(before);
        let entry = steps.entry()?;
        let now = entry.colors.as_deref().cloned().unwrap_or_default();
        if let Some((gone, _)) = self.set.iter().find(|(k, v)| v.is_none() && now.get(k).is_none()) {
            return Err(refuse(format_args!("there is no design color {} to delete", quoted(gone))));
        }
        let changed: Vec<(&Text, Rgb8, Option<Rgb8>)> = self.set.iter().filter_map(|(k, v)| now.get(k).filter(|old| *v != Some(**old)).map(|old| (k, *old, *v))).collect();
        // What keeps the old color as its own: every deleted one, and with no repaint every changed one.
        let mut keep_old: JsMap<String, Rgb8> = JsMap::new();
        for (k, old, new) in &changed {
            if new.is_none() || !self.repaint {
                keep_old.set(k.to_string(), *old);
            }
        }
        let mut colors = now.clone();
        for (k, v) in &self.set {
            match v {
                Some(c) => colors.insert(k.clone(), *c),
                None => drop(colors.remove(k)),
            }
        }
        let mut next = (*entry).clone();
        if keep_old.iter().next().is_some() {
            next.stacks = keep_own(&entry, &keep_old);
        }
        next.colors = (!colors.is_empty()).then(|| Arc::new(colors));
        let next = Arc::new(next);

        let repainted: Vec<(&Text, Rgb8, Rgb8)> = if self.repaint { changed.iter().filter_map(|(k, old, new)| Some((*k, *old, (*new)?))).collect() } else { vec![] };
        let names: Vec<&Text> = repainted.iter().map(|x| x.0).collect();
        let users: JsSet<Text> = next
            .textures
            .iter()
            .filter(|t| {
                let TextureSource::Stack(id) = &t.source else { return false };
                let s = next.stacks.as_ref().and_then(|s| s.get(id)).filter(|s| s.as_read.is_none());
                s.is_some_and(|s| s.layers.iter().any(|l| layer_color_names(l).iter().any(|n| names.contains(&n))))
            })
            .map(|t| t.id.clone())
            .collect();

        for (k, v) in &self.set {
            match v {
                None => steps.note(format!("The design color {k} was deleted; what used it keeps its color as its own.")),
                Some(_) if now.get(k).is_none() => steps.note(format!("{k} is a new design color.")),
                Some(_) => {}
            }
        }
        for (k, ..) in changed.iter().filter(|x| x.2.is_some()) {
            steps.note(if self.repaint { format!("{k} changed, and everything using it changed with it.") } else { format!("{k} changed; what used it keeps the old color as its own.") });
        }

        // The faces painted in each repainted color's old value, each painted in its new one. All are found on the design as it was,
        // so two colors swapped in one call both change, and each face keeps its own paint's spec, alpha and pad.
        let mut finishes = vec![];
        if !repainted.is_empty() {
            let (d, c) = (before.design(), before.companion());
            let mut by_face = JsMap::new();
            for x in faces_by_slot(d, WHAT)?.into_iter().flatten() {
                by_face.set((x.part, x.state, x.face), x.f);
            }
            for (_, old, new) in &repainted {
                let by = FacesWhere { texture: None, slot: None, paint: Some(old.map(f64::from)), effect: None, look: None };
                // Faces of one paint go in one finish.
                let mut groups: JsMap<(i8, u16, u16), (QColor, Vec<UvSelection>)> = JsMap::new();
                for sel in faces_where(d, c, &by)? {
                    let FacesOrAll::These(faces) = &sel.faces else { continue };
                    let state = if let Some(StateOrAll::One(s)) = sel.state { Some(s) } else { None };
                    for &face in faces {
                        let Some(f) = by_face.get(&(sel.part, state, face)) else { continue };
                        let Some(p) = decode_face_attr(f.mesh.attr(f.face))?.paint else { continue };
                        let [r, g, b] = new.map(|v| u16::from(v) * 257);
                        let (_, at) = groups.get_or_set((p.spec, p.a, p.pad), || (QColor { r, g, b, ..p }, vec![]));
                        match at.last_mut() {
                            Some(m) if m.part == sel.part && m.state == sel.state => {
                                if let FacesOrAll::These(l) = &mut m.faces {
                                    l.push(face);
                                }
                            }
                            _ => at.push(UvSelection { part: sel.part, faces: FacesOrAll::These(vec![face]), state: sel.state, include: Some(UvSelectionInclude::All), fault: None }),
                        }
                    }
                }
                finishes.extend(groups.iter().map(|(_, (paint, faces))| {
                    let mut patch = AttrPatch::default();
                    patch.paint = Some(Some(*paint));
                    SetFinish { faces: faces.clone(), patch: FinishPatch(patch) }
                }));
            }
        }

        steps.set_entry(&next);
        for op in finishes {
            steps.run(Arc::new(op))?;
        }
        if !users.is_empty() {
            steps.run(Arc::new(CommitSheets { only: Some(users) }))?;
        }
        Ok(steps.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_layers_that_name_a_color_are_made_its_owners() {
        let mut was: JsMap<String, Rgb8> = JsMap::new();
        was.set("hull".to_owned(), [1, 2, 3]);
        let layer = PaintLayer {
            id: Text::from("layer-1"), name: Text::from("Fill"), kind: crate::companion::LayerKind::Fill, visible: true, opacity: 1.0, blend: crate::companion::Blend::Normal,
            mask: None, file: None, sha256: None, fill: Some(LayerFill::Color(LayerColor::Name(Text::from("hull")))), recipe: None, extra: None,
        };
        let own = own_layer(&layer, &was).unwrap();
        assert_eq!(own.fill, Some(LayerFill::Color(LayerColor::Rgba([1, 2, 3, 255]))));
        assert!(own_layer(&own, &was).is_none());
    }
}

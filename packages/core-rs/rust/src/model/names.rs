// SPDX-License-Identifier: MIT
//! The names an options object may have (model/names.ts): one that means nothing is refused, with the one it is like, since
//! a misspelt option would not apply and nobody would know.

use crate::format::errors::SohError;
use crate::js::json::Map;
use crate::js::jsstr::to_lower_case;
use crate::wire::Value;
use std::borrow::Cow;

/// What people call things that have another name here, and that name.
pub type Meant<'a> = &'a [(&'a str, &'a str)];

/// A name for comparing: lower case, colour for color, and without a last s.
fn plain(k: &str) -> Vec<u16> {
    let s = to_lower_case(k).replace("color", "colour");
    s.strip_suffix('s').unwrap_or(&s).encode_utf16().collect()
}

/// How many letters must be put in, left out, changed or swapped with the next to make `a` into `b`.
fn typos(a: &[u16], b: &[u16]) -> usize {
    let (mut before, mut row): (Vec<usize>, Vec<usize>) = (vec![], (0..=b.len()).collect());
    for i in 1..=a.len() {
        let mut next = vec![i];
        for j in 1..=b.len() {
            let same = a[i - 1] == b[j - 1];
            let mut n = (row[j] + 1).min(next[j - 1] + 1).min(row[j - 1] + usize::from(!same));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                n = n.min(before[j - 2] + 1);
            }
            next.push(n);
        }
        (before, row) = (row, next);
    }
    row[b.len()]
}

/// The one of `names` that `k` is like: by what is meant, by spelling, by the first four letters, or by a letter in three
/// wrong at most.
pub fn like_name<'a>(k: &str, names: &[&'a str], meant: Meant) -> Option<&'a str> {
    let m = plain(meant.iter().find(|(n, _)| *n == k).map_or(k, |(_, to)| to));
    // No misspelling, and the comparing would be slow.
    if m.len() > 64 {
        return None;
    }
    let find = |good: &dyn Fn(&[u16]) -> bool| names.iter().copied().find(|n| good(&plain(n)));
    find(&|n| n == m).or_else(|| if m.len() > 3 { find(&|n| n.starts_with(&m[..4])) } else { None }).or_else(|| find(&|n| typos(&m, n) <= m.len() / 3))
}

/// What more to say of a name that is like none of the known ones.
pub type Hint<'a> = Option<&'a dyn Fn(&str) -> Option<String>>;

/// Refuses a name `o` has that isn't in `names`; `hint` may say more of one that is like none of them.
pub fn check_names(o: &Map, names: &[&str], place: &str, what: &str, meant: Meant, hint: Hint) -> Result<(), SohError> {
    for (k, _) in o.iter() {
        if names.iter().any(|n| k == n) {
            continue;
        }
        let k = k.to_string();
        let like = like_name(&k, names, meant).map(str::to_owned).or_else(|| hint?(&k)).map_or_else(String::new, |l| format!("; did you mean {l}?"));
        // "the options" are many: "the options have no ...".
        let many = place == "options" || place.strip_suffix("options").is_some_and(|s| !s.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
        let (has, it) = if many { ("have", "they have") } else { ("has", "it has") };
        return Err(SohError::new(format!("{what}: {place} {has} no \"{k}\"{like} ({it} {})", names.join(", "))));
    }
    Ok(())
}

/// A typed array as the object it is to what reads names, its elements by index; any other value as it is.
pub fn by_fields(v: &Value) -> Cow<'_, Value> {
    fn object(xs: impl Iterator<Item = f64>) -> Cow<'static, Value> {
        let mut m = Map::new();
        for (i, x) in xs.enumerate() {
            m.insert(i.to_string(), Value::Num(x));
        }
        Cow::Owned(Value::Obj(m))
    }
    match v {
        Value::Bytes(a) => object(a.iter().map(|x| f64::from(*x))),
        Value::F32s(a) => object(a.iter().map(|x| f64::from(*x))),
        Value::F64s(a) => object(a.iter().copied()),
        Value::U16s(a) => object(a.iter().map(|x| f64::from(*x))),
        Value::U32s(a) => object(a.iter().map(|x| f64::from(*x))),
        Value::I32s(a) => object(a.iter().map(|x| f64::from(*x))),
        _ => Cow::Borrowed(v),
    }
}

/// Refuses options that aren't an object, null or left out, and a name in them that isn't in `names`.
pub fn check_options(o: Option<&Value>, names: &[&str], place: &str, what: &str, meant: Meant, hint: Hint) -> Result<(), SohError> {
    let o = o.map(by_fields);
    match o.as_deref() {
        None | Some(Value::Null | Value::Undef) => Ok(()),
        Some(Value::Obj(m)) => check_names(m, names, place, what, meant, hint),
        Some(_) => Err(SohError::new(format!("{what}: the options must be an object"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &[&str] = &["distanceFt", "colour", "segments", "keepUVs", "at"];

    #[test]
    fn a_name_is_like_another_by_meaning_spelling_or_a_typo() {
        let like = |k: &str| like_name(k, NAMES, &[("length", "distanceFt")]);
        assert_eq!([like("length"), like("Color"), like("SEGMENT"), like("dist"), like("segemnts"), like("ta")], [Some("distanceFt"), Some("colour"), Some("segments"), Some("distanceFt"), Some("segments"), None]);
        assert_eq!((like("xyz"), like(&"a".repeat(70)), like("egments")), (None, None, Some("segments")));
        assert_eq!((typos(&[1, 2, 3], &[2, 1, 3]), typos(&[1, 2], &[]), typos(&[1, 2, 3], &[1, 3])), (1, 2, 1));
    }

    #[test]
    fn a_name_that_means_nothing_is_refused_with_the_one_it_is_like() {
        let of = |k: &str| {
            let mut m = Map::new();
            m.insert(k.to_owned(), Value::Null);
            m
        };
        let said = |k: &str, place: &str, hint: Hint| check_names(&of(k), &["at", "keep"], place, "can't cut", &[], hint).err().map(|e| e.message);
        assert_eq!(said("at", "the options", None), None);
        assert_eq!(said("kep", "the options", None).as_deref(), Some("can't cut: the options have no \"kep\"; did you mean keep? (they have at, keep)"));
        assert_eq!(said("zzz", "a link", Some(&|k| Some(format!("not {k}")))).as_deref(), Some("can't cut: a link has no \"zzz\"; did you mean not zzz? (it has at, keep)"));
        assert_eq!(said("zzz", "myoptions", None).as_deref(), Some("can't cut: myoptions has no \"zzz\" (it has at, keep)"));
        assert_eq!(check_options(Some(&Value::Num(1.0)), &[], "the options", "x", &[], None).err().map(|e| e.message).as_deref(), Some("x: the options must be an object"));
        assert!(check_options(None, &[], "the options", "x", &[], None).is_ok());
    }
}

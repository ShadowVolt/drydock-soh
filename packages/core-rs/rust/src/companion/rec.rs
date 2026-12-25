// SPDX-License-Identifier: MIT
//! Records with keys that are data, as the companion holds them. JavaScript walks an object's keys that are whole numbers
//! first, in ascending order, and then the others as they were set; the order reaches the file, warnings and notes.

use crate::format::parts::PartId;
use crate::js::json::{array_index, Key};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

/// A text a user or a file gave: UTF-16 with a lone surrogate in it is kept.
pub type Text = Key;

/// A record by part id. A part id's text is always a whole number, so its order is that of the numbers.
pub type IdMap<T> = BTreeMap<PartId, T>;

/// Keys are looked up one by one up to this many; past it, through an index made when first asked.
const SCAN: usize = 8;

/// A record by any text, in JavaScript's order.
pub struct Rec<T> {
    items: Vec<(Text, T)>,
    /// How many of them, from the front, have a whole number as their key.
    numbered: usize,
    lookup: OnceLock<HashMap<String, usize>>,
}

impl<T> Default for Rec<T> {
    fn default() -> Rec<T> {
        Rec { items: Vec::new(), numbered: 0, lookup: OnceLock::new() }
    }
}

impl<T: Clone> Clone for Rec<T> {
    fn clone(&self) -> Rec<T> {
        Rec { items: self.items.clone(), numbered: self.numbered, lookup: OnceLock::new() }
    }
}

impl<T: PartialEq> PartialEq for Rec<T> {
    fn eq(&self, o: &Rec<T>) -> bool {
        self.items == o.items
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Rec<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<T> Rec<T> {
    pub fn new() -> Rec<T> {
        Rec::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn place(&self, k: &Text) -> Option<usize> {
        // The numbers come first, in order, and need no lookup.
        if let Some(n) = k.as_str().and_then(array_index) {
            return self.items[..self.numbered].binary_search_by_key(&Some(n), |(k, _)| k.as_str().and_then(array_index)).ok();
        }
        match k {
            Key::Str(s) if self.items.len() > SCAN => {
                let all = self.lookup.get_or_init(|| self.items.iter().enumerate().filter_map(|(i, (k, _))| Some((k.as_str()?.to_owned(), i))).collect());
                all.get(s).copied()
            }
            _ => self.items.iter().position(|(e, _)| e == k),
        }
    }

    pub fn get(&self, k: &Text) -> Option<&T> {
        self.place(k).map(|i| &self.items[i].1)
    }

    /// Sets a key as `o[k] = v` does: one that is there keeps its place, a new one goes where JavaScript puts it.
    pub fn insert(&mut self, k: Text, v: T) {
        if let Some(i) = self.place(&k) {
            self.items[i].1 = v;
            return;
        }
        let number = |k: &Text| k.as_str().and_then(array_index);
        match number(&k) {
            Some(n) => {
                let at = self.items[..self.numbered].partition_point(|(k, _)| number(k).is_some_and(|m| m < n));
                self.items.insert(at, (k, v));
                self.numbered += 1;
                self.lookup = OnceLock::new();
            }
            // Built once and added to: a record of many keys is mostly made a key at a time.
            None => {
                if let (Some(all), Some(s)) = (self.lookup.get_mut(), k.as_str()) {
                    all.insert(s.to_owned(), self.items.len());
                }
                self.items.push((k, v));
            }
        }
    }

    pub fn remove(&mut self, k: &Text) -> Option<T> {
        let i = self.place(k)?;
        self.lookup = OnceLock::new();
        self.numbered -= usize::from(i < self.numbered);
        Some(self.items.remove(i).1)
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&Text, &T)> + DoubleEndedIterator + Clone {
        self.items.iter().map(|(k, v)| (k, v))
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = &T> + Clone {
        self.items.iter().map(|(_, v)| v)
    }
}

impl<T> FromIterator<(Text, T)> for Rec<T> {
    fn from_iter<I: IntoIterator<Item = (Text, T)>>(items: I) -> Rec<T> {
        let mut out = Rec::new();
        items.into_iter().for_each(|(k, v)| out.insert(k, v));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(r: &Rec<u32>) -> Vec<String> {
        r.iter().map(|(k, _)| k.to_string()).collect()
    }

    #[test]
    fn keys_come_in_javascripts_order() {
        let mut r: Rec<u32> = ["b", "10", "a", "2", "01", "4294967295"].iter().enumerate().map(|(i, k)| (Text::from(*k), i as u32)).collect();
        assert_eq!(keys(&r), ["2", "10", "b", "a", "01", "4294967295"]);
        r.insert("b".into(), 9);
        r.insert("3".into(), 7);
        assert_eq!(keys(&r), ["2", "3", "10", "b", "a", "01", "4294967295"]);
        assert_eq!((r.get(&"b".into()), r.get(&"3".into()), r.get(&"x".into())), (Some(&9), Some(&7), None));
        assert_eq!((r.remove(&"2".into()), r.remove(&"2".into())), (Some(3), None));
        r.insert("1".into(), 5);
        assert_eq!(keys(&r), ["1", "3", "10", "b", "a", "01", "4294967295"]);
    }

    /// Past SCAN keys there is a lookup, which every change has to keep right.
    #[test]
    fn a_long_record_finds_each_key_after_each_change() {
        let mut r: Rec<u32> = Rec::new();
        let all = |r: &Rec<u32>| r.items.iter().all(|(k, v)| r.get(k) == Some(v));
        for i in 0..40 {
            r.insert(Text::from(format!("room-{i}")), i);
            assert!(all(&r));
            r.insert(Text::from(format!("{}", 40 - i)), 100 + i);
            assert!(all(&r) && r.get(&Text::from("room-x")).is_none());
        }
        r.remove(&"room-3".into());
        assert!(all(&r) && r.get(&"room-3".into()).is_none() && r.len() == 79);
        // A new key is added to the lookup, which isn't made anew.
        r.insert("room-41".into(), 41);
        assert!(r.lookup.get().is_some() && all(&r));
    }

    #[test]
    fn many_keys_are_found_after_each_change() {
        let mut r = Rec::new();
        for i in 0..40u32 {
            r.insert(format!("room-{i}").as_str().into(), i);
            assert_eq!(r.get(&format!("room-{}", i / 2).as_str().into()), Some(&(i / 2)));
        }
        r.remove(&"room-3".into());
        assert_eq!((r.get(&"room-3".into()), r.get(&"room-39".into()), r.len()), (None, Some(&39), 39));
        let lone = Text::from_units(&[0xd800]);
        r.insert(lone.clone(), 77);
        assert_eq!(r.get(&lone), Some(&77));
    }
}

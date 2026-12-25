// SPDX-License-Identifier: MIT
//! JavaScript's Map and Set: found by key, walked in the order the keys were first put in. The core walks them, and that
//! order shows in its results, so a map or set that is ever walked is one of these and never a `HashMap`. Setting a key
//! that is there keeps its place; a key deleted and set again goes to the end.

use std::collections::HashMap;
use std::hash::Hash;

#[derive(Clone)]
pub struct JsMap<K, V> {
    /// None where a key was deleted.
    list: Vec<Option<(K, V)>>,
    at: HashMap<K, usize>,
}

impl<K, V> Default for JsMap<K, V> {
    fn default() -> Self {
        JsMap { list: vec![], at: HashMap::new() }
    }
}

impl<K: Eq + Hash + Clone, V> JsMap<K, V> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    pub fn get(&self, k: &K) -> Option<&V> {
        self.list[*self.at.get(k)?].as_ref().map(|e| &e.1)
    }

    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        self.list[*self.at.get(k)?].as_mut().map(|e| &mut e.1)
    }

    pub fn has(&self, k: &K) -> bool {
        self.at.contains_key(k)
    }

    /// Sets a key's value, and gives the one it had.
    pub fn set(&mut self, k: K, v: V) -> Option<V> {
        if let Some(old) = self.get_mut(&k) {
            return Some(std::mem::replace(old, v));
        }
        self.at.insert(k.clone(), self.list.len());
        self.list.push(Some((k, v)));
        None
    }

    /// The value of a key, put in by `make` when it isn't there yet.
    pub fn get_or_set(&mut self, k: K, make: impl FnOnce() -> V) -> &mut V {
        let i = match self.at.get(&k) {
            Some(i) => *i,
            None => {
                self.set(k, make());
                self.list.len() - 1
            }
        };
        &mut self.list[i].get_or_insert_with(|| unreachable!("a key's place holds its value")).1
    }

    pub fn delete(&mut self, k: &K) -> Option<V> {
        let i = self.at.remove(k)?;
        let gone = self.list[i].take();
        if self.list.len() > 32 && self.at.len() * 2 < self.list.len() {
            self.list.retain(Option::is_some);
            self.at = self.list.iter().flatten().enumerate().map(|(i, e)| (e.0.clone(), i)).collect();
        }
        gone.map(|e| e.1)
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.at.clear();
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&K, &V)> + Clone {
        self.list.iter().flatten().map(|e| (&e.0, &e.1))
    }

    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = (&K, &mut V)> {
        self.list.iter_mut().flatten().map(|e| (&e.0, &mut e.1))
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &K> + Clone {
        self.iter().map(|e| e.0)
    }

    pub fn values(&self) -> impl DoubleEndedIterator<Item = &V> + Clone {
        self.iter().map(|e| e.1)
    }

    pub fn into_entries(self) -> impl Iterator<Item = (K, V)> {
        self.list.into_iter().flatten()
    }
}

impl<K: Eq + Hash + Clone, V> FromIterator<(K, V)> for JsMap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(all: I) -> Self {
        let mut m = JsMap::new();
        all.into_iter().for_each(|(k, v)| drop(m.set(k, v)));
        m
    }
}

#[derive(Clone)]
pub struct JsSet<K>(JsMap<K, ()>);

impl<K> Default for JsSet<K> {
    fn default() -> Self {
        JsSet(JsMap::default())
    }
}

impl<K: Eq + Hash + Clone> JsSet<K> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has(&self, k: &K) -> bool {
        self.0.has(k)
    }

    /// Whether it wasn't there yet.
    pub fn add(&mut self, k: K) -> bool {
        self.0.set(k, ()).is_none()
    }

    pub fn delete(&mut self, k: &K) -> bool {
        self.0.delete(k).is_some()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &K> + Clone {
        self.0.keys()
    }
}

impl<K: Eq + Hash + Clone> FromIterator<K> for JsSet<K> {
    fn from_iter<I: IntoIterator<Item = K>>(all: I) -> Self {
        JsSet(all.into_iter().map(|k| (k, ())).collect())
    }
}

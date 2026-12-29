/// C# Dictionary entries in slot order. Lookups are linear; buckets never determine enumeration.
#[derive(Clone)]
pub(crate) struct Dictionary<K, V> {
    slots: Vec<Option<(K, V)>>,
    free: Vec<usize>,
    version: u32,
}

impl<K, V> Default for Dictionary<K, V> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            version: 0,
        }
    }
}

impl<K: PartialEq, V> Dictionary<K, V> {
    pub fn iter(&self) -> impl Iterator<Item = &(K, V)> {
        self.slots.iter().flatten()
    }
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.slots.iter_mut().flatten().map(|(_, v)| v)
    }
    pub fn get<Q: ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: PartialEq<Q>,
    {
        self.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn get_mut<Q: ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: PartialEq<Q>,
    {
        let entry = self.slots.iter_mut().flatten().find(|(k, _)| k == key);
        entry.map(|(_, v)| v)
    }
    pub fn ensure(&mut self, key: K)
    where
        V: Default,
    {
        if self.get(&key).is_none() {
            self.set(key, V::default());
        }
    }
    /// 8912E08–2C increments even for an overwrite; 8913150–3218 pops the free head.
    pub fn set(&mut self, key: K, value: V) {
        self.version = self.version.wrapping_add(1);
        if let Some(old) = self.get_mut(&key) {
            *old = value;
        } else if let Some(i) = self.free.pop() {
            self.slots[i] = Some((key, value));
        } else {
            self.slots.push(Some((key, value)));
        }
    }
    /// 8913CC4–CF4 does not reset the slot count when the last key leaves.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let i = self
            .slots
            .iter()
            .position(|v| v.as_ref().is_some_and(|(k, _)| k == key))?;
        self.version = self.version.wrapping_add(1);
        self.free.push(i);
        self.slots[i].take().map(|(_, v)| v)
    }
    /// 891238C resets both lists and increments the version even when empty.
    pub fn clear(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.slots.clear();
        self.free.clear();
    }
    /// 8E2C91C: a direct walk across battle callbacks, not a copy of the keys.
    pub fn enumerator(&self) -> impl FnMut(&Self) -> Option<Result<(K, V), ()>> + use<K, V>
    where
        K: Clone,
        V: Clone,
    {
        let (version, mut index) = (self.version, 0);
        move |map| {
            // 8E2C950 throws before testing the end, even after the last callback.
            if version != map.version {
                return Some(Err(()));
            }
            while let Some(slot) = map.slots.get(index) {
                index += 1;
                if let Some(row) = slot {
                    return Some(Ok(row.clone()));
                }
            }
            None
        }
    }
}

#[test]
fn recipient_slots_survive_empty_but_not_clear() {
    let mut m = Dictionary::default();
    m.set(1, 1);
    m.set(2, 2);
    m.remove(&1);
    m.remove(&2);
    m.set(3, 3);
    m.set(4, 4);
    let mut next = m.enumerator();
    m.set(4, 5);
    assert_eq!(next(&m), Some(Err(())));
    assert_eq!(m.iter().copied().collect::<Vec<_>>(), [(4, 5), (3, 3)]);
    m.remove(&4);
    m.clear();
    let mut empty = m.enumerator();
    m.remove(&4);
    assert_eq!(empty(&m), None);
    m.clear();
    assert_eq!(empty(&m), Some(Err(())));
    assert_eq!(m.version, 10);
    assert!(m.slots.is_empty() && m.free.is_empty());
}

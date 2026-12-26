use std::marker::PhantomData;
use std::sync::{Arc, Weak};

/// A reference to a value in a [`Heap`]. Each copy means the same value, and the value stays as long as
/// there is one, whoever has made it. A clone of the battle has values of its own for the same
/// references.
pub(crate) struct Handle<T> {
    slot: Arc<usize>,
    of: PhantomData<fn() -> T>,
}

impl<T> std::fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{}", self.slot)
    }
}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.slot, &other.slot)
    }
}
impl<T> Eq for Handle<T> {}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        Self {
            slot: Arc::clone(&self.slot),
            of: PhantomData,
        }
    }
}

/// The values that more than one part of a battle refers to.
#[derive(Clone)]
pub(crate) struct Heap<T> {
    /// Nobody can ask for the value of a slot whose handles are gone. The next one takes its place.
    slots: Vec<(Weak<usize>, T)>,
    free: Vec<usize>,
    /// How many slots there are before [`Self::insert`] next looks for free ones. It is twice the
    /// number of those in use then, so that a search costs no more than the inserts before it.
    full: usize,
}

impl<T> Default for Heap<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            full: 64,
        }
    }
}

impl<T> Heap<T> {
    pub fn insert(&mut self, value: T) -> Handle<T> {
        if self.free.is_empty() && self.slots.len() >= self.full {
            let dead = |(i, (slot, _)): (usize, &(Weak<usize>, T))| {
                (slot.strong_count() == 0).then_some(i)
            };
            self.free = self.slots.iter().enumerate().filter_map(dead).collect();
            self.full = self.full.max(2 * (self.slots.len() - self.free.len()));
        }
        let index = self.free.pop().unwrap_or(self.slots.len());
        let slot = Arc::new(index);
        let entry = (Arc::downgrade(&slot), value);
        match self.slots.get_mut(index) {
            Some(free) => *free = entry,
            None => self.slots.push(entry),
        }
        Handle {
            slot,
            of: PhantomData,
        }
    }

    pub fn get(&self, handle: &Handle<T>) -> &T {
        &self.slots[*handle.slot].1
    }

    pub fn get_mut(&mut self, handle: &Handle<T>) -> &mut T {
        &mut self.slots[*handle.slot].1
    }
}

#[test]
fn a_value_stays_for_its_last_handle_and_a_clone_has_its_own() {
    let mut heap = Heap::default();
    let kept = heap.insert(0);
    let shared = kept.clone();
    // Far more than ever are in use at once.
    for value in 1..10_000 {
        heap.insert(value);
    }
    assert!(heap.slots.len() <= 64, "{} slots", heap.slots.len());
    let mut copy = heap.clone();
    *copy.get_mut(&shared) = 7;
    assert_eq!((*heap.get(&kept), *copy.get(&kept)), (0, 7));
    drop(kept);
    for value in 1..10_000 {
        heap.insert(value);
    }
    assert_eq!(*heap.get(&shared), 0);
}

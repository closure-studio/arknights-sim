use super::BuffData;
use crate::engine::{BuffId, Fp, PrecisePeriodicTimer};
use std::sync::Arc;

/// ElementType (cs 473427): the elements that a unit withstands for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Element {
    Sanity = 1,
    Water,
    Fire,
    Dark,
    Anger,
}

pub(crate) const ELEMENTS: [Element; 5] = [
    Element::Sanity,
    Element::Water,
    Element::Fire,
    Element::Dark,
    Element::Anger,
];

/// EPBreakBuffData (cs 469129): what follows as nothing is left of an element.
#[derive(Clone, Debug)]
pub(crate) struct ElementBreak {
    /// The seconds that the recovery of an operator takes, and of any other unit (27C7AA4).
    pub ally: f32,
    pub other: f32,
    /// All that hurts is in these buffs.
    pub buffs: Vec<Arc<BuffData>>,
}

/// Entity.m_epArray and m_epRecoverTimer with the EPController (cs 490622) of the unit.
#[derive(Clone)]
pub(crate) struct Elements {
    left: [Fp; ELEMENTS.len()],
    /// A point of each element at a time.
    pub timer: PrecisePeriodicTimer,
    /// m_isInBreakRecovery.
    pub recovering: bool,
    /// m_epRecoverTotal and m_epRecoverElapsed.
    pub total: Fp,
    pub elapsed: Fp,
    /// m_epBreakElementBuffs.
    pub buffs: Vec<BuffId>,
}

impl Elements {
    pub fn new(max: Fp, period: Fp) -> Self {
        Self {
            left: [max; ELEMENTS.len()],
            timer: PrecisePeriodicTimer::new(period),
            recovering: false,
            total: Fp::from(0),
            elapsed: Fp::from(0),
            buffs: Vec::new(),
        }
    }
    /// What is left before `element` breaks.
    pub fn left(&self, element: Element) -> Fp {
        self.left[element as usize - 1]
    }
    pub fn set(&mut self, element: Element, left: Fp) {
        self.left[element as usize - 1] = left;
    }
    /// All of them as the unit comes on the field (27BD158-94).
    pub fn fill(&mut self, max: Fp) {
        self.left = [max; ELEMENTS.len()];
    }
    /// 27C393C-CC: each keeps its share of the `old` maximum. Nobody hears of it.
    pub fn rescale(&mut self, old: Fp, max: Fp) {
        self.left = self.left.map(|left| left / old * max);
    }
}

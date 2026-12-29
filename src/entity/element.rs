use crate::engine::{Blackboard, BlackboardValue, BuffId, Fp, PrecisePeriodicTimer};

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

/// By the name that the data have for it.
pub(crate) const ELEMENT_NAMES: [(&str, Element); 5] = [
    ("SANITY", Element::Sanity),
    ("WATER", Element::Water),
    ("FIRE", Element::Fire),
    ("DARK", Element::Dark),
    ("ANGER", Element::Anger),
];

/// EPBreakBuffData (cs 469129): what follows as nothing is left of an element.
#[derive(Clone, Debug)]
pub(crate) struct ElementBreak {
    /// The seconds that the recovery of an operator takes, and of any other unit (27C7AA4).
    pub ally: f32,
    pub other: f32,
    /// `elementBuffs`: all that hurts is in these entries of buff_table.json.
    pub buffs: Vec<String>,
}

impl ElementBreak {
    /// What its buffs are given for a recovery that takes this long (_CreateBrokenBuff 27C75C8).
    pub fn board(seconds: f32) -> Blackboard {
        let mut board = Blackboard::default();
        board.put("ep_break_duration", BlackboardValue::Number(seconds));
        board
    }
}

/// Entity.m_epArray and m_epRecoverTimer with the EPController (cs 490622) of the unit.
#[derive(Clone)]
pub(crate) struct Elements {
    pub left: [Fp; ELEMENTS.len() + 1],
    /// A point of each element at a time.
    pub timer: PrecisePeriodicTimer,
    /// m_isInBreakRecovery.
    pub recovering: bool,
    /// recoveryType, the last one that has broken.
    pub element: Option<Element>,
    /// m_epRecoverTotal and m_epRecoverElapsed.
    pub total: Fp,
    pub elapsed: Fp,
    /// m_epBreakElementBuffs.
    pub buffs: Vec<BuffId>,
}

impl Elements {
    pub fn new(left: [Fp; ELEMENTS.len() + 1], period: Fp) -> Self {
        Self {
            left,
            timer: PrecisePeriodicTimer::new(period),
            recovering: false,
            element: None,
            total: Fp::from(0),
            elapsed: Fp::from(0),
            buffs: Vec::new(),
        }
    }
    pub fn clear_times(&mut self) {
        (self.total, self.elapsed) = (Fp::from(0), Fp::from(0));
    }
    /// What is left before `element` breaks.
    pub fn left(&self, element: Element) -> Fp {
        self.left[element as usize]
    }
    pub fn set(&mut self, element: Element, left: Fp) {
        self.left[element as usize] = left;
    }
    /// 27B37C8 / 2B089B4: if no element is strictly below maxEp, minEpType is NONE.
    #[allow(dead_code, reason = "W3 37")]
    pub fn minimum(&self, max: Fp) -> Fp {
        self.left[1..]
            .iter()
            .copied()
            .min()
            .filter(|&value| value < max)
            .unwrap_or(self.left[0])
    }
    /// 27C393C-CC: only real elements keep their share of the `old` maximum.
    pub fn rescale(&mut self, old: Fp, max: Fp) {
        for left in &mut self.left[1..] {
            *left = *left / old * max;
        }
    }
}

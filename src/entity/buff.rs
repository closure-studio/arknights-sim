use super::Panel;
use crate::engine::Fp;

/// An attribute that a [`Modifier`] can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attribute {
    /// A change keeps the share of HP that the unit has. A unit dies if that rounds to no HP.
    MaxHp,
    Atk,
    Def,
    /// Magic resistance, 0 to 100.
    Res,
    /// 100 is the normal speed. A change also rescales what is left of a cooldown.
    AttackSpeed,
    /// Seconds per attack at speed 100. A change also rescales what is left of a cooldown.
    BaseAttackTime,
    /// HP per second. A change keeps the time that has passed since the last point.
    HpRecovery,
    /// The share of the maximum HP that is added to [`Self::HpRecovery`].
    HpRecoveryByMaxHp,
}

impl Attribute {
    pub(super) fn slot(self) -> usize {
        match self {
            Self::MaxHp => Panel::HP,
            Self::Atk => Panel::ATK,
            Self::Def => Panel::DEF,
            Self::Res => Panel::RES,
            Self::AttackSpeed => Panel::ATTACK_SPEED,
            Self::BaseAttackTime => Panel::BASE_ATTACK_TIME,
            Self::HpRecovery => Panel::HP_RECOVERY_PER_SEC,
            Self::HpRecoveryByMaxHp => Panel::HP_RECOVERY_PER_SEC_BY_MAX_HP_RATIO,
        }
    }
}

/// FormulaItemType: where the value enters
/// `((base + additions) * max(0, 1 + multipliers) + final additions) * final scalers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Addition,
    Multiplier,
    FinalAddition,
    /// A factor. A negative value -x stands for the factor 1 - x.
    FinalScaler,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modifier {
    pub attribute: Attribute,
    pub operation: Operation,
    pub value: Fp,
}

/// A state that a unit is in while any of its buffs has the flag. An enemy that its data makes immune
/// to stuns is never `Stunned`; there is no other immunity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    /// It is read in three places:
    /// - The state poll of the unit's update ends its cast and enters STUN. A unit in BORN is not
    ///   polled: an enemy goes to MOVE first and is stunned one tick later, an operator goes from
    ///   BORN straight to STUN. The first poll without the flag only returns to MOVE or IDLE;
    ///   moving and attacking start with the next one.
    /// - Blocking, later in an operator's update, asks for the flag and not the state. With it the
    ///   operator releases every enemy it holds and blocks none; the update that finds it gone can
    ///   block again. A stunned enemy stays blocked and can be blocked.
    /// - The end of a cast, mostly in `Phase::CoroutineSimulateTick`, does not start another one
    ///   with the flag. A flag that comes after the state poll leaves the hit of that tick alone.
    Stunned,
    /// Heals leave it alone: none selects it, and one that reaches it all the same is cancelled. Its
    /// own HP recovery goes on.
    HealFree,
    /// An enemy with it is not blocked. The first update that finds it blocked releases it, after
    /// its state and the end of its buffs; it stops where it is and moves on once its cast has
    /// ended. An operator with it releases every enemy it holds and blocks none, as with `Stunned`.
    BlockFree,
    /// No search selects it, neither for an attack nor for a heal of its own side, not even an
    /// operator that holds it. Whoever has it as a target already goes on: a cast takes effect, and
    /// a held enemy keeps striking its blocker. All damage is then cancelled, while a heal counts.
    Invincible,
}

/// What `BattleController::add_buff` puts on a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buff {
    /// One word that no other buff of the unit has.
    pub key: String,
    /// Seconds from the next update of the unit on; `None` lasts until the buff is removed.
    pub lifetime: Option<Fp>,
    pub modifiers: Vec<Modifier>,
    pub flags: Vec<Flag>,
}

impl Buff {
    pub(crate) fn changes_attack_time(&self) -> bool {
        let times = [Attribute::AttackSpeed, Attribute::BaseAttackTime];
        self.modifiers.iter().any(|m| times.contains(&m.attribute))
    }
}

/// A buff on its unit. Its lifetime is what is left of it.
#[derive(Clone)]
pub(crate) struct Active {
    pub uid: u32,
    pub buff: Buff,
    /// Set by Buff.MarkFinish 274199C, which takes its key, flags and modifiers away. It then waits
    /// for its finish, which updates its attributes once more.
    pub ended: bool,
}

/// The buffs that modify one attribute, which has a HashSet of them (cs 219337). It enumerates its
/// places in ascending order (8DB4E54-EB8), which shows where scalers are multiplied and truncated.
#[derive(Clone, Default)]
pub(super) struct Modifying {
    places: Vec<Option<u32>>,
    /// The empty places, the one that was freed last at the end.
    free: Vec<usize>,
}

impl Modifying {
    /// 6EE5338-6EE53E8.
    pub fn add(&mut self, uid: u32) {
        match self.free.pop() {
            Some(place) => self.places[place] = Some(uid),
            None => self.places.push(Some(uid)),
        }
    }
    /// 6EE2C7C-CB0: without its last buff it forgets the free places.
    pub fn remove(&mut self, uid: u32) {
        let place = self.places.iter().position(|&p| p == Some(uid));
        let place = place.expect("a buff is in the set of each attribute it modifies");
        self.places[place] = None;
        self.free.push(place);
        if self.free.len() == self.places.len() {
            *self = Self::default();
        }
    }
    pub fn uids(&self) -> impl Iterator<Item = u32> + '_ {
        self.places.iter().copied().flatten()
    }
}

/// Attributes._CalculateAttributeValue 26FFE48, with `buffs` in the order of [`Modifying`].
pub(super) fn effective<'a>(base: Panel, slot: usize, buffs: impl Iterator<Item = &'a Buff>) -> Fp {
    let (zero, one) = (Fp::from(0), Fp::from(1));
    let (mut addition, mut multiplier, mut last, mut scale) = (zero, one, zero, one);
    for buff in buffs {
        // Buff._LoadAttributesModifier 274015C folds the scalers of one buff first.
        let mut own = one;
        for m in buff.modifiers.iter().filter(|m| m.attribute.slot() == slot) {
            let value = m.value;
            match m.operation {
                Operation::Addition => addition = addition + value,
                Operation::Multiplier => multiplier = multiplier + value,
                Operation::FinalAddition => last = last + value,
                // SharedUtils.ProcessFinalScaler 41559CC.
                Operation::FinalScaler if value < zero => own = own * (one + value),
                Operation::FinalScaler => own = own * value,
            }
        }
        scale = scale * own;
    }
    let raw = Fp::from_raw(base.0[slot]);
    let value = ((raw + addition) * multiplier.max(zero) + last) * scale;
    Panel::clamp(slot, value)
}

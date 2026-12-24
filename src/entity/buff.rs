use super::Panel;
use crate::engine::Fp;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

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
    pub(crate) fn slot(self) -> usize {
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
    /// Whatever sets its HP leaves at least 1: a hit, a point of recovery or a change of the
    /// maximum. The flag itself sets nothing, so less than 1 stays until then. A hit still counts and
    /// is not cancelled. The flag comes before the modifiers of its own buff and goes before them.
    Undeadable,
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
    /// Native takes such a lifetime for zero (273E870).
    pub(crate) fn is_over(&self) -> bool {
        self.lifetime.is_some_and(|t| t < Fp::EN5)
    }
    pub(crate) fn changes_attack_time(&self) -> bool {
        let times = [Attribute::AttackSpeed, Attribute::BaseAttackTime];
        self.modifiers.iter().any(|m| times.contains(&m.attribute))
    }
    /// Those that it modifies, in ascending order.
    fn slots(&self) -> Vec<usize> {
        let slots = self.modifiers.iter().map(|m| m.attribute.slot());
        slots.collect::<BTreeSet<_>>().into_iter().collect()
    }
}

/// What the template of a buff does while the buff lasts, besides its modifiers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Nodes.SwitchMode: the unit is in this one of its modes.
    Mode(usize),
    /// Nodes.Evade 31D8BF4: this share of the damage of these types misses the unit.
    Evade {
        physical: bool,
        arts: bool,
        probability: Fp,
    },
    /// Nodes.AtkScaleUp 32285D8 after an IfTarget 32E4734: this scales the attack of the unit for a
    /// hit on a flying target.
    ScaleOnFlyer(Fp),
    /// Nodes.AtkScaleUp after a CheckBlocked 32EFBF8: the same for a hit on an enemy that anyone
    /// blocks.
    ScaleOnBlocked(Fp),
    /// Nodes.DamageScale 322C0B4: this scales what the unit's hits take, after the defence.
    DamageScale(Fp),
    /// Nodes.CreateBuff 31B13F0 after a VertifyTarget 32F6DDC: a hit on the unit, cancelled or not,
    /// puts this on whoever it comes from.
    Counter(Arc<Buff>),
    /// Nodes.ModifyCost 31D48D8: whatever the unit kills brings this much cost.
    CostOnKill(i32),
    /// Nodes.ConsumeTrySetHpZeroModifier 3279838: it takes the first change that would leave the unit
    /// no HP, unless the unit is undeadable, and makes way for this.
    Endure(Endure),
}

/// What comes for a buff that has kept its unit alive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Endure {
    /// The share of the maximum HP that it heals before its modifiers count.
    pub heal: Fp,
    pub buff: Arc<Buff>,
}

/// A buff on its unit. Its lifetime is what is left of it.
#[derive(Clone)]
struct Active {
    uid: u32,
    buff: Buff,
    effect: Option<Effect>,
    /// `disableOverride` 0: of the buffs with its key that have this too, only the first acts.
    grouped: bool,
    /// Buff.isEnabled +200. Its modifiers, flags and effect count only now, but a buff that waits
    /// for another one of its key counts down all the same (274CB74).
    enabled: bool,
    /// Its place in the set of each slot that it modifies, while it is enabled.
    places: BTreeMap<usize, usize>,
    /// Set by Buff.MarkFinish 274199C, which takes its key, flags and modifiers away. It then waits
    /// for its finish, which updates its attributes once more.
    ended: bool,
}

/// The places of the buffs that modify one attribute, which has a HashSet of them (cs 219337).
#[derive(Clone, Default)]
struct Modifying {
    len: usize,
    /// The empty places, the one that was freed last at the end.
    free: Vec<usize>,
}

impl Modifying {
    /// 6EE5338-6EE53E8.
    fn add(&mut self) -> usize {
        self.free.pop().unwrap_or_else(|| {
            self.len += 1;
            self.len - 1
        })
    }
    /// 6EE2C7C-CB0: without its last buff it forgets the free places.
    fn remove(&mut self, place: usize) {
        self.free.push(place);
        if self.free.len() == self.len {
            *self = Self::default();
        }
    }
}

/// A buff that has left the list: the slots that `Unit::retouch` still has to update, after the
/// unit is back in its default mode if the buff held another one.
pub(crate) struct Finished {
    pub slots: Vec<usize>,
    pub holds_mode: bool,
}

/// A buff that has just ended and waits for its finish.
pub(crate) struct Ended {
    pub uid: u32,
    pub slots: Vec<usize>,
    /// Those that its flags have finished (26FF17C, 276CFB8), after its own update.
    pub finished: Vec<Finished>,
}

/// The buffs of one unit. A change returns the slots that `Unit::retouch` then has to update.
#[derive(Clone, Default)]
pub(crate) struct Buffs {
    /// In the order of their UIDs.
    list: Vec<Active>,
    /// By slot.
    modifying: BTreeMap<usize, Modifying>,
}

impl Buffs {
    fn enabled(&self) -> impl Iterator<Item = &Active> {
        self.list.iter().filter(|active| active.enabled)
    }
    /// Those that act.
    pub fn iter(&self) -> impl Iterator<Item = &Buff> {
        self.enabled().map(|active| &active.buff)
    }
    /// What the templates of those that act do, in the order in which they hear of an event: each
    /// has the default priority, so that of their UIDs.
    pub fn effects(&self) -> impl Iterator<Item = &Effect> {
        self.enabled().filter_map(|active| active.effect.as_ref())
    }
    /// The first of those that act which takes a lethal change (276B8F8), by its UID.
    pub fn enduring(&self) -> Option<(u32, Endure)> {
        self.enabled().find_map(|active| match &active.effect {
            Some(Effect::Endure(next)) => Some((active.uid, next.clone())),
            _ => None,
        })
    }
    /// The UIDs of those that have not ended, as the list is now. Later changes leave them alone.
    pub fn uids(&self) -> Vec<u32> {
        let active = self.list.iter().filter(|active| !active.ended);
        active.map(|active| active.uid).collect()
    }
    #[must_use]
    pub fn add(
        &mut self,
        uid: u32,
        buff: Buff,
        effect: Option<Effect>,
        grouped: bool,
    ) -> Vec<usize> {
        // NewBuff 274D45C lists a buff before its start, in which a mode can bring others.
        let place = self.list.partition_point(|active| active.uid < uid);
        let active = Active {
            uid,
            buff,
            effect,
            grouped,
            enabled: false,
            places: BTreeMap::new(),
            ended: false,
        };
        self.list.insert(place, active);
        self.enable_next()
    }
    /// OverrideGroup._DoUpdateInternal 274CB74 after one was added or has ended: the first buff of
    /// each key acts, for what is left of it, and one without a group at once (274D788).
    #[must_use]
    pub fn enable_next(&mut self) -> Vec<usize> {
        let waits = |next: &Active| {
            let mut acting = self.enabled();
            let leads = |other: &Active| other.grouped && other.buff.key == next.buff.key;
            let done = next.enabled || next.ended;
            !(done || next.grouped && acting.any(leads))
        };
        let Some(next) = self.list.iter().position(waits) else {
            return Vec::new();
        };
        let active = &mut self.list[next];
        active.enabled = true;
        let slots = active.buff.slots();
        for &slot in &slots {
            let modifying = self.modifying.entry(slot).or_default();
            active.places.insert(slot, modifying.add());
        }
        slots
    }
    /// Buff.MarkFinish 274199C for the first one that has not ended and that `is` accepts, up to
    /// [`Self::enable_next`]. Only one that acts has an OnDisable 2744318.
    #[must_use]
    pub fn end(&mut self, is: impl Fn(u32, &Buff) -> bool) -> Option<Ended> {
        let found = |active: &Active| !active.ended && is(active.uid, &active.buff);
        // This one counts as ended only after its flags have finished the others (2741AAC).
        let mut buffs = self.list.iter();
        let flags = buffs.any(|active| found(active) && !active.buff.flags.is_empty());
        let finished = if flags { self.finish() } else { Vec::new() };
        let active = self.list.iter_mut().find(|active| found(active))?;
        (active.enabled, active.ended) = (false, true);
        let places = std::mem::take(&mut active.places);
        for (&slot, &place) in &places {
            self.modifying.entry(slot).or_default().remove(place);
        }
        Some(Ended {
            uid: active.uid,
            slots: places.into_keys().collect(),
            finished,
        })
    }
    /// BuffContainer._CheckFinishedBuffs 274D7E4, from the last buff to the first (8C9C8FC). The
    /// OnFinish of each, 2744500, runs its action and calls RemoveModifier again (27445D8), which
    /// finds nothing in the sets and updates the attributes all the same (26FF118-58).
    ///
    /// It cannot kill: whatever else changes the HP comes after a finish, so the ratio of the
    /// maximum finds the HP that it has left itself, and takes 1 raw at most.
    #[must_use]
    pub fn finish(&mut self) -> Vec<Finished> {
        let mut finished = Vec::new();
        while let Some(index) = self.list.iter().rposition(|active| active.ended) {
            let active = self.list.remove(index);
            finished.push(Finished {
                slots: active.buff.slots(),
                holds_mode: matches!(active.effect, Some(Effect::Mode(_))),
            });
        }
        finished
    }
    /// BuffContainer.Clear 275A30C: takes them all off. Returns the UIDs of those that had not ended,
    /// each with whether it held a mode.
    pub fn clear(&mut self) -> Vec<(u32, bool)> {
        let active = std::mem::take(self).list.into_iter().filter(|a| !a.ended);
        let holds = |active: &Active| matches!(active.effect, Some(Effect::Mode(_)));
        active.map(|active| (active.uid, holds(&active))).collect()
    }
    /// Buff.OnTick 2744640: whether the lifetime of this one is over now. One that has ended, or is
    /// gone, does nothing. A status counts down by `resisted` instead of `dt`: `statusResistable`
    /// AUTOMATIC holds for STUNNED (274A910, 27448A0).
    pub fn tick(&mut self, uid: u32, dt: Fp, resisted: Fp) -> bool {
        let mut buffs = self.list.iter_mut();
        let Some(active) = buffs.find(|active| active.uid == uid && !active.ended) else {
            return false;
        };
        let status = active.buff.flags.contains(&Flag::Stunned);
        let lifetime = &mut active.buff.lifetime;
        *lifetime = lifetime.map(|left| left - if status { resisted } else { dt });
        lifetime.is_some_and(|left| left <= Fp::from(0))
    }
    /// Attributes._CalculateAttributeValue 26FFE48. The set enumerates its places in ascending order
    /// (8DB4E54-EB8), which shows where scalers are multiplied and truncated.
    pub fn effective(&self, base: Panel, slot: usize) -> Fp {
        let placed = self.list.iter();
        let placed = placed.filter_map(|a| Some((*a.places.get(&slot)?, &a.buff)));
        let buffs: BTreeMap<_, _> = placed.collect();
        let (zero, one) = (Fp::from(0), Fp::from(1));
        let (mut addition, mut multiplier, mut last, mut scale) = (zero, one, zero, one);
        for buff in buffs.values() {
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
}

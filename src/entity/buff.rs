use super::{Lists, Panel, Passive};
use crate::engine::action::ActionList;
use crate::engine::{BoardRef, BuffEvent, Call, Fp, ObjectPtr};
use std::cmp::Reverse;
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
    /// The taunt level, -2 to 2. Whoever chooses by hatred prefers the higher whole level.
    TauntLevel,
    /// How much volume of enemies an operator can block. If it falls below what the operator blocks, the
    /// last enemies go at once until the rest fits. None comes back before the operator next searches.
    /// It does nothing on an enemy.
    BlockCnt,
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
            Self::TauntLevel => Panel::TAUNT,
            Self::BlockCnt => Panel::BLOCK,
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

/// A state that a unit is in while any of its buffs has the flag. One that is immune to stuns, by a
/// `StunImmune` or as an enemy by its data, is never `Stunned`; there is no other immunity.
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
    /// An operator with it gets no SP by time, by its attacks or by damage that it takes
    /// (27C684C, 27C6484). The time that has passed towards the next point stays, and what a cast
    /// without a target gives back comes all the same (27C270C).
    SpRecoverStopped,
    /// It starts no attack and no heal of its own (27B167C), while a skill can be used. An operator that
    /// attacks stops in its next update, which cuts the cast (2B738C8, 100-p57-k #87732-87736); the cast
    /// of an enemy goes on.
    ForceDisarmed,
    /// No search of its own side selects it (2B2573C), and no aura enters it: one that meets it so stays
    /// away also when the flag has gone. An aura that has entered before stays.
    AllyTargetFree,
    /// It hides `Stunned` as long as it lasts (2700480). A stun still comes and counts down.
    StunImmune,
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
    /// The sum that Buff._CalculatePriority 2742CE0 makes of its modifiers.
    pub(crate) fn weight(&self) -> Fp {
        let sums = |m: &&Modifier| m.operation != Operation::FinalScaler;
        let values = self.modifiers.iter().filter(sums).map(|m| m.value);
        values.fold(Fp::from(0), |sum, value| sum + value)
    }
    /// The group of a buff whose data names neither a group nor a priority.
    pub(crate) fn group(&self) -> Group {
        Group {
            key: self.key.clone(),
            priority: Group::priority(self.weight()),
            unique: false,
        }
    }
    /// Those that it modifies, in ascending order.
    fn slots(&self) -> Vec<usize> {
        let slots = self.modifiers.iter().map(|m| m.attribute.slot());
        slots.collect::<BTreeSet<_>>().into_iter().collect()
    }
}

/// Where a buff competes with others (OverrideGroup, `disableOverride` 0): of those on a unit with one
/// `key`, only one acts, that with the highest priority, and of those the first (273ED1C).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    /// `overrideKey`, or the key of the buff (4354718).
    pub key: String,
    pub priority: i32,
    /// `overrideType` UNIQUE: it takes no other buff until its only one has had its finish, as only that
    /// takes one out of it (274C900-10, 274DA1C-70).
    pub unique: bool,
}

impl Group {
    /// That of a buff with a negative `priority` in its data (43546AC, 2742F5C-FC8).
    pub fn priority(weight: Fp) -> i32 {
        (weight * Fp::from(1000)).round().as_int()
    }
}

/// A buff on its unit. Its lifetime is what is left of it.
#[derive(Clone)]
struct Active {
    uid: u32,
    /// Whoever has put it on, who can be gone.
    source: Option<ObjectPtr>,
    buff: Buff,
    /// Buff.blackboard, which is its own from its creation on.
    board: BoardRef,
    lists: Lists,
    group: Option<Group>,
    /// The buff that it is derived from and ends with, by its UID (Buff +270 of that one).
    parent: Option<u32>,
    /// Buff.isEnabled +200. Its modifiers, flags and nodes count only now, but a buff that waits for
    /// another one of its group counts down all the same (274CB74). The nodes for its start and its
    /// finish never ask for it.
    enabled: bool,
    /// Its place in the set of each slot that it modifies, while it is enabled.
    places: BTreeMap<usize, usize>,
    life: Life,
    /// Buff+280: the events whose nodes it runs just now, each within the one before it.
    running: Call<Vec<BuffEvent>>,
}

/// Buff.MarkFinish 274199C disables a buff first, which takes its key, flags and modifiers away and
/// updates its attributes (2741AA4), and marks it as finished only then (+1FA, 2741AAC). What the
/// update of the HP brings about therefore finds a buff that neither acts nor has ended.
#[derive(Clone, Copy, PartialEq)]
enum Life {
    /// NewBuff 274D45C has listed it and runs its start, before which nothing enables it.
    Starting,
    Lasting,
    Ending,
    /// It waits for its finish, which updates its attributes once more.
    Ended,
}

impl Active {
    fn change(&self) -> Change {
        Change {
            slots: self.buff.slots(),
            flagged: !self.buff.flags.is_empty(),
        }
    }
    /// Whether it comes before `other` in the group of both (Buff.CompareTo 273ED1C).
    fn leads(&self, other: &Self) -> bool {
        let (Some(own), Some(group)) = (&self.group, &other.group) else {
            return false;
        };
        let rank = |group: &Group, uid| (Reverse(group.priority), uid);
        own.key == group.key && rank(own, self.uid) < rank(group, other.uid)
    }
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

/// What still has to follow once a buff has come into or gone from the sets.
#[derive(Default)]
pub(crate) struct Change {
    /// The slots to update, in ascending order.
    pub slots: Vec<usize>,
    /// Whether it has flags, each of which AddModifier and RemoveModifier report last (26FD7C4,
    /// 26FF17C, 26FE1F0).
    pub flagged: bool,
}

/// What becomes of a buff after its start.
pub(crate) enum Started {
    Lasts(Change),
    /// Its finish follows at once (274D730, 274D7B4).
    Over,
    /// It has left with its unit, which its start has killed.
    Gone,
}

/// A buff that begins to end.
pub(crate) struct Ending {
    /// Whether it has lasted till now. Otherwise the row of its end is there, or it is still in its start
    /// and has no row at all.
    pub lasted: bool,
    pub change: Change,
    /// The key of its group.
    pub group: Option<String>,
}

/// The walks over the list that are under way, each within the one before it.
#[derive(Default)]
struct Walk {
    depth: usize,
    /// The members as the outermost one has found them (GetEnumerator 8C9C4BC). It says nothing of
    /// their state.
    copy: Arc<[u32]>,
}

/// The buffs of one unit.
#[derive(Clone, Default)]
pub(crate) struct Buffs {
    /// In the order of their UIDs.
    list: Vec<Active>,
    /// Those that have had their finish and are still objects.
    finished: Vec<Active>,
    /// By slot.
    modifying: BTreeMap<usize, Modifying>,
    walk: Call<Walk>,
}

impl Buffs {
    /// Begins a walk and returns its members, which are those of the walk that it is in.
    pub fn begin_walk(&mut self) -> Arc<[u32]> {
        if self.walk.0.depth == 0 {
            self.walk.0.copy = self.list.iter().map(|active| active.uid).collect();
        }
        self.walk.0.depth += 1;
        Arc::clone(&self.walk.0.copy)
    }
    pub fn end_walk(&mut self) {
        self.walk.0.depth -= 1;
    }
    /// What a walk that began now would go over, as far as it is still in the list.
    fn members(&self) -> impl Iterator<Item = &Active> {
        let Walk { depth, copy } = &self.walk.0;
        let walked = |active: &&Active| *depth == 0 || copy.contains(&active.uid);
        self.list.iter().filter(walked)
    }
    /// This one, by its UID and whatever its state, until it is recycled.
    fn find(&self, uid: u32) -> Option<&Active> {
        let mut all = self.list.iter().chain(&self.finished);
        all.find(|active| active.uid == uid)
    }
    fn find_mut(&mut self, uid: u32) -> Option<&mut Active> {
        let mut all = self.list.iter_mut().chain(&mut self.finished);
        all.find(|active| active.uid == uid)
    }
    pub fn has(&self, uid: u32) -> bool {
        self.find(uid).is_some()
    }
    pub fn source(&self, uid: u32) -> Option<ObjectPtr> {
        self.find(uid)?.source
    }
    pub fn board(&self, uid: u32) -> Option<&BoardRef> {
        Some(&self.find(uid)?.board)
    }
    /// The opposite of Buff.isFinishedOrDisabled.
    pub fn acts(&self, uid: u32) -> bool {
        self.find(uid).is_some_and(|active| active.enabled)
    }
    /// Buff.isFinished.
    pub fn is_finished(&self, uid: u32) -> bool {
        self.find(uid)
            .is_none_or(|active| active.life == Life::Ended)
    }
    /// `statusResistable` AUTOMATIC holds for STUNNED (274A910, 27448A0).
    pub fn resistable(&self, uid: u32) -> bool {
        let stuns = |active: &Active| active.buff.flags.contains(&Flag::Stunned);
        self.find(uid).is_some_and(stuns)
    }
    /// RecycleBuffNextFrame 275AB44: it is no object any more.
    pub fn recycle(&mut self, uid: u32) {
        self.finished.retain(|active| active.uid != uid);
    }
    fn enabled(&self) -> impl Iterator<Item = &Active> {
        self.list.iter().filter(|active| active.enabled)
    }
    /// Those that act.
    pub fn iter(&self) -> impl Iterator<Item = &Buff> {
        self.enabled().map(|active| &active.buff)
    }
    /// _CheckBuffsActionValid 275C270: whether one that acts has any node for `event`.
    pub fn hears(&self, event: BuffEvent) -> bool {
        let nodes = |active: &Active| active.lists.get(&event).is_some_and(|n| !n.is_empty());
        self.members().any(|active| active.enabled && nodes(active))
    }
    /// The nodes of this one for `event`, until [`Self::leave`], unless its own nodes have brought the
    /// event too often (2741C88).
    pub fn enter(&mut self, uid: u32, event: BuffEvent) -> Option<Lists> {
        let lists = Lists::clone(self.lists(uid)?);
        if lists.get(&event).is_none_or(ActionList::is_empty) {
            return None;
        }
        let running = &mut self.find_mut(uid)?.running.0;
        let depth = running.iter().filter(|&&other| other == event).count();
        let limit = event.row().limit;
        if limit != 0 && depth >= limit {
            return None;
        }
        running.push(event);
        Some(lists)
    }
    pub fn lists(&self, uid: u32) -> Option<&Lists> {
        Some(&self.find(uid)?.lists)
    }
    /// Its nodes are through (2741CF8-D24). They can have recycled it.
    pub fn leave(&mut self, uid: u32) {
        if let Some(active) = self.find_mut(uid) {
            active.running.0.pop();
        }
    }
    /// Whether this one lasts and has this key.
    pub fn keyed(&self, uid: u32, key: &str) -> bool {
        let keyed = |active: &Active| active.life == Life::Lasting && active.buff.key == key;
        self.find(uid).is_some_and(keyed)
    }
    /// Whether this one is in the list with another key than these.
    pub fn other(&self, uid: u32, kept: &[String]) -> bool {
        let mut list = self.list.iter();
        list.any(|active| active.uid == uid && !kept.contains(&active.buff.key))
    }
    /// The UIDs of those that last and are derived from this one, as the list is now.
    pub fn derived(&self, parent: u32) -> Vec<u32> {
        let lasting = self.list.iter().filter(|a| a.life == Life::Lasting);
        let derived = lasting.filter(|active| active.parent == Some(parent));
        derived.map(|active| active.uid).collect()
    }
    /// Buff.AddDerivedBuff 2743C70, if the new one is still there.
    pub fn derive(&mut self, uid: u32, parent: u32) {
        if let Some(active) = self.list.iter_mut().find(|active| active.uid == uid) {
            active.parent = Some(parent);
        }
    }
    /// Takes the first one with another key than these off the list, without an end (275A710-750,
    /// 275B480-574).
    pub fn drop_other(&mut self, kept: &[String]) -> Option<Change> {
        let other = |active: &Active| !kept.contains(&active.buff.key);
        let mut active = self.list.remove(self.list.iter().position(other)?);
        self.vacate(std::mem::take(&mut active.places));
        Some(active.change())
    }
    /// Lists the next buff for its start (274D6B8), which can bring others and does not find it
    /// enabled.
    pub fn list(
        &mut self,
        uid: u32,
        source: Option<ObjectPtr>,
        board: BoardRef,
        passive: Passive,
        lists: Lists,
    ) {
        let Passive { buff, group, .. } = passive;
        self.list.push(Active {
            uid,
            source,
            buff,
            board,
            lists,
            group,
            parent: None,
            enabled: false,
            places: BTreeMap::new(),
            life: Life::Starting,
            running: Call::default(),
        });
    }
    /// What NewBuff does after the start of this one (274D724-B4). One without a lifetime is over now
    /// and leaves at once, as does one that its group does not take; any other acts or joins its group.
    #[must_use]
    pub fn started(&mut self, uid: u32) -> Started {
        let Some(at) = self.list.iter().position(|active| active.uid == uid) else {
            return Started::Gone;
        };
        let next = &self.list[at];
        let joined = self.list.iter().filter(|a| a.life != Life::Starting);
        let mut groups = joined.filter_map(|active| active.group.as_ref());
        let refused = |group: &Group| group.unique && groups.any(|other| other.key == group.key);
        // Its own start can have ended it (274D72C).
        let over = next.life == Life::Ended || next.buff.is_over();
        if over || next.group.as_ref().is_some_and(refused) {
            let mut over = self.list.remove(at);
            over.life = Life::Ended;
            self.finished.push(over);
            return Started::Over;
        }
        self.list[at].life = Life::Lasting;
        let group = self.list[at].group.as_ref().map(|group| group.key.clone());
        Started::Lasts(match group {
            Some(group) => self.enable_next(&group),
            None => self.enable(at),
        })
    }
    /// OverrideGroup._DoUpdateInternal 274CB74 of the group with this key, after a buff was added to it
    /// or has ended: its first one acts, for what is left of it.
    #[must_use]
    pub fn enable_next(&mut self, group: &str) -> Change {
        let lasts = |active: &&Active| active.life == Life::Lasting;
        let waits = |next: &Active| {
            let mut lasting = self.list.iter().filter(lasts);
            let within = next.group.as_ref().is_some_and(|own| own.key == group);
            within && !next.enabled && lasts(&next) && !lasting.any(|other| other.leads(next))
        };
        let next = self.list.iter().position(waits);
        next.map_or_else(Change::default, |next| self.enable(next))
    }
    fn enable(&mut self, at: usize) -> Change {
        let active = &mut self.list[at];
        active.enabled = true;
        let change = active.change();
        for &slot in &change.slots {
            let modifying = self.modifying.entry(slot).or_default();
            active.places.insert(slot, modifying.add());
        }
        change
    }
    /// The rest of the same update: one that has acted so far, and that now has another one before it,
    /// waits for that (274CC30-48). It keeps counting down and has not ended.
    #[must_use]
    pub fn displace(&mut self) -> Option<Change> {
        let led = |active: &Active| self.enabled().any(|other| other.leads(active));
        let led = self
            .list
            .iter()
            .position(|active| active.enabled && led(active))?;
        let active = &mut self.list[led];
        active.enabled = false;
        let places = std::mem::take(&mut active.places);
        self.vacate(places);
        Some(self.list[led].change())
    }
    fn vacate(&mut self, places: BTreeMap<usize, usize>) {
        for (slot, place) in places {
            self.modifying.entry(slot).or_default().remove(place);
        }
    }
    /// The first half of Buff.MarkFinish 274199C, up to 2741AA4, unless this one has ended. Only one that
    /// acts has an OnDisable 2744318 (273E790).
    #[must_use]
    pub fn end(&mut self, uid: u32) -> Option<Ending> {
        let mut buffs = self.list.iter_mut();
        let active = buffs.find(|active| active.uid == uid && active.life != Life::Ended)?;
        let lasted = active.life == Life::Lasting;
        let change = if active.enabled {
            active.change()
        } else {
            Change::default()
        };
        (active.enabled, active.life) = (false, Life::Ending);
        let group = active.group.as_ref().map(|group| group.key.clone());
        let places = std::mem::take(&mut active.places);
        self.vacate(places);
        Some(Ending {
            lasted,
            change,
            group,
        })
    }
    /// The second half, from 2741AAC up to [`Self::enable_next`]. The unit may have died since.
    pub fn ended(&mut self, uid: u32) {
        if let Some(active) = self.list.iter_mut().find(|active| active.uid == uid) {
            active.life = Life::Ended;
        }
    }
    /// Whether any waits for its finish.
    pub fn has_ended(&self) -> bool {
        self.list.iter().any(|active| active.life == Life::Ended)
    }
    /// Takes this one off the list, if it has ended, and returns what its finish updates. Its OnFinish
    /// 2744500 runs its nodes and then calls RemoveModifier again (27445D8), which finds nothing in the
    /// sets and updates the attributes all the same (26FF118-58).
    pub fn finish(&mut self, uid: u32) -> Option<Change> {
        let ended = |active: &Active| active.uid == uid && active.life == Life::Ended;
        let active = self.list.remove(self.list.iter().position(ended)?);
        let change = active.change();
        self.finished.push(active);
        Some(change)
    }
    /// Buff.OnTick 2744640: whether the lifetime of this one is over now. One that has ended, or is
    /// gone, does nothing. A status counts down by `resisted` instead of `dt`: `statusResistable`
    /// AUTOMATIC holds for STUNNED (274A910, 27448A0).
    pub fn tick(&mut self, uid: u32, dt: Fp, resisted: Fp) -> bool {
        let mut buffs = self.list.iter_mut();
        let Some(active) = buffs.find(|active| active.uid == uid && active.life == Life::Lasting)
        else {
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

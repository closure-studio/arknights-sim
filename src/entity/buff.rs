use super::{BuffData, BuffTemplate, LifeType, Limits, Lists, OverrideType, Panel};
use crate::engine::action::ActionList;
use crate::engine::{
    Blackboard, BoardRef, BuffEvent, BuffId, Call, Fp, ObjectPtr, PrecisePeriodicTimer,
};
use crate::trace::Event;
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
    /// One word. Of the buffs of a unit with one key only one acts at a time: that whose modifiers
    /// other than the final scalers have the highest sum, and of those the first.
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
}

/// A buff on its unit, from its creation until it is recycled.
#[derive(Clone)]
pub(crate) struct BuffState {
    pub uid: u32,
    /// Whoever has put it on, who can be gone.
    source: Option<ObjectPtr>,
    pub data: Arc<BuffData>,
    /// Buff.blackboard, which is its own from its creation on.
    board: BoardRef,
    lists: Lists,
    /// Its place in the list goes by this, the highest first.
    event_priority: i32,
    /// m_lifeTime. Below zero it has no end.
    pub lifetime: Fp,
    /// m_remainingTime, which alone counts down, and only from zero up (2744640).
    pub remaining: Fp,
    /// m_existingTime.
    pub existing: Fp,
    /// m_triggerCnt: how often it still triggers by itself, below zero without a limit.
    triggers: i32,
    timer: PrecisePeriodicTimer,
    /// m_stackCnt.
    stack: i32,
    /// m_maxValidStackCnt, how much of `stack` counts. Below zero all of it does. A group sets it.
    most_valid: i32,
    /// 274015C, for its `stack`.
    modifiers: Vec<Modifier>,
    /// Of those of one group, only that with the highest priority acts, and of those the first (273ED1C).
    pub priority: i32,
    /// Buff.overrideKey, if it has one: where it competes with others.
    group: Option<String>,
    /// m_derivedBuffs, which end with it.
    derived: Vec<BuffId>,
    /// m_started. The nodes of its start have run.
    started: bool,
    /// m_isManuallyEnabled: whether it would act but for the state of its unit.
    wanted: bool,
    /// m_isActuallyEnabled. Its modifiers, flags and nodes count only now, but it counts down all the
    /// same. The nodes for its start and its finish never ask for it.
    enabled: bool,
    /// m_isLateEnabled: the second pass of an update has still to tell that it is enabled. It stays so
    /// while the buff does not act.
    late: bool,
    /// m_isFinished, which [`Self::is_finished`] asks beside its lifetime.
    finished: bool,
    /// m_isActuallyFinished: its finish has come.
    left: bool,
    /// m_needRemove.
    unwanted: bool,
    /// Whether NewBuff returns it, or will.
    stays: bool,
    /// Its row in the trace, until it is there. One that does not stay has none.
    row: Option<Event>,
    /// Its place in the set of each slot that it modifies, while it is enabled.
    places: BTreeMap<usize, usize>,
    /// Buff+280: the events whose nodes it runs just now, each within the one before it.
    running: Call<Vec<BuffEvent>>,
}

/// Who gives a new buff, and what it competes in.
pub(crate) struct Given {
    pub source: Option<ObjectPtr>,
    pub group: Option<String>,
}

impl BuffState {
    /// Buff.Reset 273F160 with the nodes of its `template`. Whatever it is of its `data` and its own
    /// `board`, it reads here, and only its stack reads the board for it again.
    pub fn reset(
        uid: u32,
        given: Given,
        data: &Arc<BuffData>,
        (board, own): (&Blackboard, BoardRef),
        template: &BuffTemplate,
    ) -> Self {
        let lifetime = data.lifetime(board);
        let remaining = board.number(data.remaining_key()).map(Fp::from_float);
        let modifiers = data.modifiers(board, 1);
        let (triggers, timer) = data.trigger(board);
        Self {
            uid,
            source: given.source,
            data: Arc::clone(data),
            board: own,
            lists: Lists::clone(&template.lists),
            // BuffConfig.GetOnEventPriority 2BEE49C.
            event_priority: data.event_priority.unwrap_or(template.priority),
            lifetime,
            // 273F898-8A8.
            remaining: remaining.unwrap_or(lifetime),
            existing: Fp::from(0),
            triggers,
            timer,
            stack: 1,
            most_valid: -1,
            priority: data.priority(board, &modifiers),
            modifiers,
            group: given.group,
            derived: Vec::new(),
            started: false,
            wanted: false,
            enabled: false,
            late: false,
            finished: false,
            left: false,
            unwanted: false,
            stays: false,
            row: None,
            places: BTreeMap::new(),
            running: Call::default(),
        }
    }
    /// Buff.isFinished 273E7E4.
    fn is_finished(&self) -> bool {
        self.finished || self.started && self.lifetime.near(Fp::from(0))
    }
    /// The slots that it modifies, as Attributes.AddModifier and RemoveModifier mark them.
    fn slots(&self) -> Vec<usize> {
        let slots = self.modifiers.iter().map(|m| m.attribute.slot());
        slots.collect::<BTreeSet<_>>().into_iter().collect()
    }
    fn change(&self) -> Touched {
        Touched {
            slots: self.slots(),
            flagged: !self.data.flags.is_empty(),
        }
    }
    /// Its place in its group, the first one first (Buff.CompareTo 273ED1C).
    fn rank(&self) -> (Reverse<i32>, u32) {
        (Reverse(self.priority), self.uid)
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
pub(crate) struct Touched {
    /// The slots to update, in ascending order.
    pub slots: Vec<usize>,
    /// Whether it has flags, each of which AddModifier and RemoveModifier report last (26FD7C4,
    /// 26FF17C, 26FE1F0).
    pub flagged: bool,
}

/// OverrideGroup (cs 288909): the buffs of one unit of which one acts. It lasts without any.
#[derive(Clone)]
struct Group {
    key: String,
    /// The type, m_maxStackCnt and m_maxValidStackCnt are those of whichever buff came first.
    limits: Limits,
    /// By [`BuffState::rank`].
    queue: Vec<u32>,
}

/// m_buffOverrideMap, a Dictionary: in the order of their coming, but the next one takes the place that
/// has been left last.
#[derive(Clone, Default)]
struct Groups {
    slots: Vec<Option<Group>>,
    free: Vec<usize>,
}

impl Groups {
    fn iter(&self) -> impl Iterator<Item = &Group> {
        self.slots.iter().flatten()
    }
    fn get(&self, key: &str) -> Option<&Group> {
        self.iter().find(|group| group.key == key)
    }
    fn get_mut(&mut self, key: &str) -> Option<&mut Group> {
        let mut groups = self.slots.iter_mut().flatten();
        groups.find(|group| group.key == key)
    }
    fn add(&mut self, group: Group) {
        match self.free.pop() {
            Some(place) => self.slots[place] = Some(group),
            None => self.slots.push(Some(group)),
        }
    }
    /// _ClearBuffOverrideMapWithWhiteList 275BA84.
    fn keep(&mut self, keys: &[&str]) {
        for (place, slot) in self.slots.iter_mut().enumerate() {
            let other = |group: &Group| !keys.contains(&group.key.as_str());
            if slot.as_ref().is_some_and(other) {
                *slot = None;
                self.free.push(place);
            }
        }
    }
}

/// What a group does with a new buff. Only one that stays joins it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Joined {
    Stays,
    /// It has gone into the stack of this one, whose modifiers can change with it.
    Stacks(u32),
    Leaves,
}

/// PriorityQueue.Add 800DCF0 with Buff.CompareTo 273ED1C.
fn enqueue(queue: &mut Vec<u32>, objects: &BTreeMap<u32, BuffState>, new: u32) {
    let rank = |uid: &u32| objects[uid].rank();
    let at = queue.partition_point(|other| rank(other) < rank(&new));
    queue.insert(at, new);
}

/// The walks over the list that are under way, each within the one before it.
#[derive(Default)]
struct Walk {
    depth: usize,
    /// The members as the outermost one has found them (GetEnumerator 8C9C4BC). It says nothing of
    /// their state.
    copy: Arc<[u32]>,
}

/// BuffContainer (cs 289099): the buffs of one unit.
///
/// Whoever has the UID of a buff has a reference to it, which holds until it is recycled. The list, the
/// map of the UIDs and the groups are places that it leaves earlier, each at a time of its own.
#[derive(Clone, Default)]
pub(crate) struct Buffs {
    objects: BTreeMap<u32, BuffState>,
    /// m_buffs. A UID that is recycled here stands for an invalid pointer.
    list: Vec<u32>,
    /// m_buffUidMap, which [`Self::mapped`] asks.
    uids: BTreeSet<u32>,
    groups: Groups,
    /// By slot.
    modifying: BTreeMap<usize, Modifying>,
    walk: Call<Walk>,
}

impl Buffs {
    /// Begins a walk and returns its members, which are those of the walk that it is in.
    pub fn begin_walk(&mut self) -> Arc<[u32]> {
        if self.walk.0.depth == 0 {
            self.walk.0.copy = self.list.clone().into();
        }
        self.walk.0.depth += 1;
        Arc::clone(&self.walk.0.copy)
    }
    pub fn end_walk(&mut self) {
        self.walk.0.depth -= 1;
    }
    /// What a walk that began now would go over.
    fn members(&self) -> impl Iterator<Item = Option<&BuffState>> {
        let Walk { depth, copy } = &self.walk.0;
        let members = if *depth == 0 { &*self.list } else { copy };
        members.iter().map(|uid| self.objects.get(uid))
    }
    /// The UIDs of those that are still objects among them.
    pub fn listed(&self) -> impl Iterator<Item = u32> {
        self.members().flatten().map(|buff| buff.uid)
    }
    pub fn has(&self, uid: u32) -> bool {
        self.objects.contains_key(&uid)
    }
    /// Whether the container finds it by its UID, which it no longer does in the finish of the buff
    /// (274E838).
    pub fn mapped(&self, uid: u32) -> bool {
        self.uids.contains(&uid)
    }
    pub fn source(&self, uid: u32) -> Option<ObjectPtr> {
        self.objects.get(&uid)?.source
    }
    pub fn board(&self, uid: u32) -> Option<&BoardRef> {
        Some(&self.objects.get(&uid)?.board)
    }
    pub fn data(&self, uid: u32) -> Option<&Arc<BuffData>> {
        Some(&self.objects.get(&uid)?.data)
    }
    /// Buff.isEnabled 273E474.
    pub fn is_enabled(&self, uid: u32) -> bool {
        self.objects.get(&uid).is_some_and(|buff| buff.enabled)
    }
    /// The opposite of Buff.isFinishedOrDisabled 273E9CC.
    pub fn acts(&self, uid: u32) -> bool {
        let acts = |buff: &BuffState| buff.enabled && !buff.is_finished();
        self.objects.get(&uid).is_some_and(acts)
    }
    /// Buff.isFinished.
    pub fn is_finished(&self, uid: u32) -> bool {
        self.objects.get(&uid).is_none_or(BuffState::is_finished)
    }
    /// `statusResistable` AUTOMATIC holds for STUNNED (274A910, 27448A0).
    pub fn resistable(&self, uid: u32) -> bool {
        let stuns = |buff: &BuffState| buff.data.flags.contains(&Flag::Stunned);
        self.objects.get(&uid).is_some_and(stuns)
    }
    /// Buff.needRemove 273E8B0.
    pub fn is_unwanted(&self, uid: u32) -> bool {
        let unwanted = |buff: &BuffState| buff.unwanted && !buff.is_finished();
        self.objects.get(&uid).is_some_and(unwanted)
    }
    /// It is no object any more. Native has it in its group for longer, but as whatever its object is used
    /// for next.
    pub fn recycle(&mut self, uid: u32) {
        self.objects.remove(&uid);
        for group in self.groups.slots.iter_mut().flatten() {
            group.queue.retain(|&other| other != uid);
        }
    }
    /// Those that count for the unit.
    pub fn iter(&self) -> impl Iterator<Item = &BuffState> {
        self.objects.values().filter(|buff| buff.enabled)
    }
    /// _CheckBuffsActionValid 275C270: whether one that acts has any node for `event`.
    pub fn hears(&self, event: BuffEvent) -> bool {
        let nodes = |buff: &BuffState| buff.lists.get(&event).is_some_and(|n| !n.is_empty());
        let mut members = self.members().flatten();
        members.any(|buff| buff.enabled && !buff.is_finished() && nodes(buff))
    }
    /// The nodes of this one for `event`, until [`Self::leave`], unless its own nodes have brought the
    /// event too often (2741C88).
    pub fn enter(&mut self, uid: u32, event: BuffEvent) -> Option<Lists> {
        let lists = Lists::clone(self.lists(uid)?);
        if lists.get(&event).is_none_or(ActionList::is_empty) {
            return None;
        }
        let running = &mut self.objects.get_mut(&uid)?.running.0;
        let depth = running.iter().filter(|&&other| other == event).count();
        let limit = event.row().limit;
        if limit != 0 && depth >= limit {
            return None;
        }
        running.push(event);
        Some(lists)
    }
    /// Whether this one runs its nodes for `event` just now.
    pub fn runs(&self, uid: u32, event: BuffEvent) -> bool {
        let runs = |buff: &BuffState| buff.running.0.contains(&event);
        self.objects.get(&uid).is_some_and(runs)
    }
    pub fn lists(&self, uid: u32) -> Option<&Lists> {
        Some(&self.objects.get(&uid)?.lists)
    }
    /// Its nodes are through (2741CF8-D24). They can have recycled it.
    pub fn leave(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.running.0.pop();
        }
    }
    /// The one after the first `at` that are derived from this one.
    pub fn derived(&self, parent: u32, at: usize) -> Option<BuffId> {
        self.objects.get(&parent)?.derived.get(at).copied()
    }
    /// Buff.AddDerivedBuff 2743C70.
    pub fn derive(&mut self, new: BuffId, parent: u32) {
        if let Some(parent) = self.objects.get_mut(&parent) {
            parent.derived.push(new);
        }
    }
    /// None is derived from this one any more.
    pub fn forget_derived(&mut self, parent: u32) {
        if let Some(parent) = self.objects.get_mut(&parent) {
            parent.derived.clear();
        }
    }
    /// The group of a new buff of these data from the operator with this `card`, or from no operator
    /// (273FB0C-273FE04). With `independentCharacterSource` a source has a group of its own, which
    /// takes over what no operator has put there. Whoever is no operator joins the first of these.
    pub fn group_key(&mut self, data: &BuffData, card: Option<u32>) -> Option<String> {
        let own = data.group();
        if !data.by_card {
            return own.map(str::to_owned);
        }
        let shared = format!("{}^", own.unwrap_or_default());
        let Some(card) = card else {
            // GetOverrideKeyCandidate 27543E0.
            let mut groups = self.groups.iter();
            let first = groups.find(|group| group.key.starts_with(&shared));
            return Some(first.map_or(shared, |group| group.key.clone()));
        };
        let own = format!("{shared}{card}");
        // EnsureOverrideIndependentKey 27545BC: the one that is removed leaves its place.
        if self.groups.get(&own).is_none() {
            if let Some(group) = self.groups.get_mut(&shared) {
                group.key.clone_from(&own);
            }
        }
        Some(own)
    }
    /// SortedDoubleBufferedBuffList.Add 274C1A4: behind the last one that has no lower event priority.
    pub fn add(&mut self, next: BuffState, row: Option<Event>) {
        let next = BuffState { row, ..next };
        let before = |uid| {
            let other = self.objects.get(uid);
            other.is_some_and(|other| next.event_priority <= other.event_priority)
        };
        let at = self.list.iter().rposition(before);
        self.list.insert(at.map_or(0, |at| at + 1), next.uid);
        self.uids.insert(next.uid);
        self.objects.insert(next.uid, next);
    }
    /// Whether its start is still to come (27446CC-E0).
    pub fn waits(&self, uid: u32) -> bool {
        let waits = |buff: &BuffState| !buff.started && !buff.finished;
        self.objects.get(&uid).is_some_and(waits)
    }
    pub fn start(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.started = true;
        }
    }
    /// Its unit takes it.
    pub fn stay(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.stays = true;
        }
    }
    /// The row of its coming, once, if it stays.
    pub fn show(&mut self, uid: u32) -> Option<Event> {
        let buff = self.objects.get_mut(&uid)?;
        buff.row.take_if(|_| buff.stays)
    }
    /// Whether the row of its end is due, once.
    pub fn hide(&mut self, uid: u32) -> bool {
        let buff = self.objects.get_mut(&uid);
        buff.is_some_and(|buff| std::mem::take(&mut buff.stays))
    }
    /// The group of this one.
    pub fn group(&self, uid: u32) -> Option<&str> {
        self.objects.get(&uid)?.group.as_deref()
    }
    /// The buff at this place of a group.
    pub fn queued(&self, group: &str, at: usize) -> Option<u32> {
        self.groups.get(group)?.queue.get(at).copied()
    }
    /// EnsureOverrideGroup 274E638 and OverrideGroup.Add 274C71C: what the group of this one does with
    /// it, which goes by the first buff there. An empty group takes the `limits` of the new one.
    pub fn join(&mut self, uid: u32, limits: Limits) -> Joined {
        let new = &self.objects[&uid];
        let key = new.group.as_ref().expect("a buff of a group joins it");
        if self.groups.get(key).is_none() {
            let (key, queue) = (key.clone(), Vec::new());
            self.groups.add(Group { key, limits, queue });
        }
        let group = self.groups.get_mut(key).expect("it was added");
        if group.queue.is_empty() {
            group.limits = limits;
        }
        let limits = group.limits;
        // 274C82C.
        let first = match (limits.kind, group.queue.first()) {
            (OverrideType::Default, _) | (_, None) => {
                enqueue(&mut group.queue, &self.objects, uid);
                if limits.kind == OverrideType::Stack {
                    let new = self.objects.get_mut(&uid).expect("it is new");
                    new.most_valid = limits.valid;
                }
                return Joined::Stays;
            }
            (_, Some(&first)) => first,
        };
        let zero = Fp::from(0);
        let (remaining, lifetime, existing) = (new.remaining, new.lifetime, new.existing);
        let first = self.objects.get_mut(&first).expect("a recycled one leaves");
        match limits.kind {
            OverrideType::Default | OverrideType::Unique => {}
            OverrideType::Stack if limits.most < 0 || first.stack < limits.most => {
                first.most_valid = limits.valid;
                // _AddStack 274A368.
                first.stack += 1;
                first.remaining = first.remaining.max(remaining);
                return Joined::Stacks(first.uid);
            }
            OverrideType::Stack => {
                if first.stack == limits.most && first.data.refills {
                    first.most_valid = limits.valid;
                    first.remaining = first.remaining.max(remaining);
                }
            }
            // _FillRemainingTime 274A530.
            OverrideType::Extend => {
                first.remaining = match lifetime < zero {
                    true => lifetime,
                    false => lifetime.max(first.remaining),
                };
                first.existing = first.existing + existing;
            }
            // _ExtendRemainingTime 274A71C.
            OverrideType::ExtendTime => {
                if lifetime >= zero {
                    first.remaining = lifetime + first.remaining;
                    first.lifetime = first.lifetime + lifetime;
                }
                first.existing = first.existing + existing;
            }
        }
        Joined::Leaves
    }
    /// Its stack, or only what of it is `valid`.
    pub fn stack(&self, uid: u32, valid: bool) -> Option<i32> {
        let buff = self.objects.get(&uid)?;
        let most = buff.most_valid;
        let whole = !valid || most < 0;
        Some(if whole {
            buff.stack
        } else {
            buff.stack.min(most)
        })
    }
    /// Its stack, if that decides its modifiers (Buff._DoUpdateStack 274227C-88).
    pub fn counted(&self, uid: u32) -> Option<i32> {
        let buff = self.objects.get(&uid)?;
        (buff.most_valid < 0 || buff.stack <= buff.most_valid).then_some(buff.stack)
    }
    /// Replaces the modifiers of this one, whether or not they count now (27422A0-D4).
    pub fn reload(&mut self, uid: u32, modifiers: Vec<Modifier>) -> Touched {
        let Some(buff) = self.objects.get_mut(&uid) else {
            return Touched::default();
        };
        buff.modifiers = modifiers;
        Touched {
            slots: buff.slots(),
            flagged: false,
        }
    }
    /// Buff.set_isEnabled 273E4EC. One that is marked as finished is not enabled again.
    pub fn enable(&mut self, uid: u32, on: bool, stunned: bool) -> Option<(BuffEvent, Touched)> {
        let buff = self.objects.get_mut(&uid)?;
        if on && buff.finished {
            return None;
        }
        buff.wanted = on;
        self.reconsider(uid, stunned)
    }
    /// Whether the state of its unit can stop this one (2744700-20).
    pub fn is_stoppable(&self, uid: u32) -> bool {
        let stoppable = |buff: &BuffState| buff.data.stunnable;
        self.objects.get(&uid).is_some_and(stoppable)
    }
    /// Buff._UpdateIsEnabledIfNotFinished 273E59C, whether its unit is `stunned` or not: the event of the
    /// change, if there is one, and what its unit has to update before that.
    pub fn reconsider(&mut self, uid: u32, stunned: bool) -> Option<(BuffEvent, Touched)> {
        let buff = self.objects.get_mut(&uid)?;
        let on = buff.wanted && !(buff.data.stunnable && stunned);
        if buff.enabled == on {
            return None;
        }
        buff.enabled = on;
        buff.late |= on;
        let change = buff.change();
        if on {
            for &slot in &change.slots {
                let place = self.modifying.entry(slot).or_default().add();
                buff.places.insert(slot, place);
            }
        } else {
            for (slot, place) in std::mem::take(&mut buff.places) {
                self.modifying.entry(slot).or_default().remove(place);
            }
        }
        let event = match on {
            true => BuffEvent::BuffEnable,
            false => BuffEvent::BuffDisable,
        };
        Some((event, change))
    }
    /// 2744BC4-BFC: whether the late notice of this one is due, which comes once.
    pub fn is_late(&mut self, uid: u32) -> bool {
        let buff = self.objects.get_mut(&uid);
        let buff = buff.filter(|buff| buff.enabled && !buff.is_finished());
        buff.is_some_and(|buff| std::mem::take(&mut buff.late))
    }
    /// The first half of Buff.MarkFinish 274199C asks this: whether it is not marked yet.
    pub fn is_marked(&self, uid: u32) -> bool {
        self.objects.get(&uid).is_none_or(|buff| buff.finished)
    }
    /// 2741AAC.
    pub fn mark(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.finished = true;
        }
    }
    /// Whether a sweep that began now would find any that has ended, or that is recycled.
    pub fn has_ended(&self) -> bool {
        let mut members = self.members();
        members.any(|buff| buff.is_none_or(BuffState::is_finished))
    }
    /// 274E808-838: it leaves the list and the map of the UIDs, before its finish.
    pub fn remove(&mut self, uid: u32) {
        self.list.retain(|&other| other != uid);
        self.uids.remove(&uid);
    }
    /// 2744584-9C: whether its finish comes now, which it does once.
    pub fn finish(&mut self, uid: u32) -> bool {
        let buff = self.objects.get_mut(&uid);
        buff.is_some_and(|buff| !std::mem::replace(&mut buff.left, true))
    }
    /// Whether its finish has come.
    pub fn has_left(&self, uid: u32) -> bool {
        self.objects.get(&uid).is_none_or(|buff| buff.left)
    }
    /// Attributes.RemoveModifier of one that is in no set any more: it updates the attributes all the
    /// same (26FF118-58).
    pub fn change(&self, uid: u32) -> Touched {
        let buff = self.objects.get(&uid);
        buff.map_or_else(Touched::default, BuffState::change)
    }
    /// OverrideGroup.Remove 274CC70: its group, if that had it.
    pub fn quit(&mut self, uid: u32) -> Option<String> {
        let key = self.objects.get(&uid)?.group.clone()?;
        let queue = &mut self.groups.get_mut(&key)?.queue;
        queue.remove(queue.iter().position(|&other| other == uid)?);
        Some(key)
    }
    /// Buff._CalculatePriority 2742CE0 with its `board` and its modifiers as they are now.
    pub fn priority(&self, uid: u32, board: &Blackboard) -> Option<i32> {
        let buff = self.objects.get(&uid)?;
        Some(buff.data.priority(board, &buff.modifiers))
    }
    /// OverrideGroup.RefreshPriority 274CCE4: gives it this priority, by which it moves in its group.
    /// Returns that, if it has it.
    pub fn set_priority(&mut self, uid: u32, priority: i32) -> Option<String> {
        self.objects.get_mut(&uid)?.priority = priority;
        let key = self.quit(uid)?;
        let group = self.groups.get_mut(&key)?;
        enqueue(&mut group.queue, &self.objects, uid);
        Some(key)
    }
    /// OverrideGroup.SetMaxStackCnt 274CE4C: how many a stack takes from now on. Whatever it has stays.
    /// Returns whether there is such a group, though only one of stacks has a limit.
    pub fn set_most(&mut self, group: &str, most: i32) -> bool {
        let Some(group) = self.groups.get_mut(group) else {
            return false;
        };
        if group.limits.kind == OverrideType::Stack {
            group.limits.most = most;
        }
        true
    }
    /// Its lifetime starts anew and is this one, if it is limited (2743F00).
    pub fn set_time(&mut self, uid: u32, time: Fp) {
        let buff = self.objects.get_mut(&uid);
        if let Some(buff) = buff.filter(|buff| buff.data.life == LifeType::Limited) {
            (buff.lifetime, buff.remaining) = (time, time);
        }
    }
    /// Buff.TryUpdateAttributeModifier 274327C: `new` takes the place of all that it adds to this attribute
    /// in this way, whatever its stack, until that changes (27402D0-7C). Nothing happens if it adds as much
    /// already (27434A8), and its unit has nothing to update while it does not act (274254C).
    pub fn set_modifier(&mut self, uid: u32, new: Modifier) -> Touched {
        let Some(buff) = self.objects.get_mut(&uid) else {
            return Touched::default();
        };
        let same = |m: &&Modifier| (m.attribute, m.operation) == (new.attribute, new.operation);
        let values = buff.modifiers.iter().filter(same).map(|m| m.value);
        let sum = values.fold(Fp::from(0), |sum, value| sum + value);
        if sum.near(new.value) {
            return Touched::default();
        }
        buff.modifiers.retain(|m| !same(&m));
        buff.modifiers.push(new);
        if !buff.enabled {
            return Touched::default();
        }
        // AddModifierToSingleAttribute 26FFB24.
        let slot = new.attribute.slot();
        let place = || self.modifying.entry(slot).or_default().add();
        buff.places.entry(slot).or_insert_with(place);
        Touched {
            slots: vec![slot],
            flagged: false,
        }
    }
    /// ClearInvalidElementsIfNotLoop 274BE3C.
    pub fn forget_recycled(&mut self) {
        if self.walk.0.depth == 0 {
            self.list.retain(|uid| self.objects.contains_key(uid));
        }
    }
    /// 275A7EC-81C.
    pub fn clear(&mut self) {
        self.list.clear();
        self.uids.clear();
        self.groups = Groups::default();
    }
    /// The end of ClearWithWhiteList 275B6D4-6F8: `kept` are the ones with these `keys` that the walks
    /// have found. Nothing asks for the first one of the list (274C03C-F8). One with another key that is
    /// new since the walks goes with the next update.
    pub fn keep(&mut self, keys: &[String], kept: &[u32]) {
        for at in (1..self.list.len()).rev() {
            let Some(buff) = self.objects.get_mut(&self.list[at]) else {
                continue;
            };
            if keys.contains(&buff.data.key) {
                continue;
            }
            if buff.is_finished() {
                self.list.remove(at);
            } else {
                buff.unwanted = true;
            }
        }
        let groups = kept.iter().filter_map(|uid| self.objects.get(uid));
        let groups: Vec<_> = groups.filter_map(|buff| buff.group.as_deref()).collect();
        self.groups.keep(&groups);
        self.uids.retain(|uid| kept.contains(uid));
    }
    /// The periodic trigger of Buff.OnTick (274472C-27447BC): whether it comes now. What an update takes
    /// too much stays for the next one. One that does not act keeps its timer as it is.
    pub fn triggers(&mut self, uid: u32, dt: Fp) -> bool {
        let buff = self.objects.get_mut(&uid);
        let Some(buff) = buff.filter(|buff| buff.enabled && buff.triggers != 0) else {
            return false;
        };
        buff.timer.update(dt);
        buff.timer.next()
    }
    /// Buff.Trigger 274174C: whether a trigger from outside takes effect. One without any left needs
    /// `force`.
    pub fn can_trigger(&self, uid: u32, force: bool) -> bool {
        let left = |buff: &BuffState| buff.triggers != 0;
        self.acts(uid) && (force || self.objects.get(&uid).is_some_and(left))
    }
    /// Buff._ResetTriggerTimer 27416A4: its next update triggers it.
    pub fn reset_timer(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.timer.make_ready();
        }
    }
    /// It has triggered (27418CC).
    pub fn triggered(&mut self, uid: u32) {
        let buff = self.objects.get_mut(&uid);
        if let Some(buff) = buff.filter(|buff| buff.triggers > 0) {
            buff.triggers -= 1;
        }
    }
    /// 27447C0-2744848: whether the time of this one is over now, which it asks for without a tolerance.
    pub fn count_down(&mut self, uid: u32, dt: Fp) -> bool {
        let zero = Fp::from(0);
        let buff = self.objects.get_mut(&uid);
        let Some(buff) = buff.filter(|buff| buff.remaining >= zero) else {
            return false;
        };
        buff.remaining = buff.remaining - dt;
        buff.remaining <= zero
    }
    /// 2744888, the last of its update.
    pub fn age(&mut self, uid: u32, dt: Fp) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.existing = buff.existing + dt;
        }
    }
    /// Buff.DecStackCntOrMarkFinish 27420BC: takes `count` off its stack, or all of it if its time is
    /// `over` and its data say so. Returns whether any is left, for another lifetime.
    pub fn unstack(&mut self, uid: u32, count: i32, over: bool) -> bool {
        let Some(buff) = self.objects.get_mut(&uid) else {
            return false;
        };
        let all = over && buff.data.empties;
        let stack = if all { 0 } else { buff.stack };
        buff.stack = stack.wrapping_sub(count).max(0);
        let left = buff.stack > 0;
        buff.remaining = if left { buff.lifetime } else { Fp::from(0) };
        left
    }
    /// Attributes._CalculateAttributeValue 26FFE48. The set enumerates its places in ascending order
    /// (8DB4E54-EB8), which shows where scalers are multiplied and truncated.
    pub fn effective(&self, base: Panel, slot: usize) -> Fp {
        let placed = self.objects.values();
        let placed = placed.filter_map(|a| Some((*a.places.get(&slot)?, &a.modifiers)));
        let buffs: BTreeMap<_, _> = placed.collect();
        let (zero, one) = (Fp::from(0), Fp::from(1));
        let (mut addition, mut multiplier, mut last, mut scale) = (zero, one, zero, one);
        for modifiers in buffs.values() {
            // Buff._LoadAttributesModifier 274015C folds the scalers of one buff first.
            let mut own = one;
            for m in modifiers.iter().filter(|m| m.attribute.slot() == slot) {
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

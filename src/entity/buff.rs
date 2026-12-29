use super::attributes::{Attribute, Terms};
use super::flags::{Flag, Masks};
use super::{AbilityPtr, BuffData, BuffTemplate, LifeType, Limits, Lists, OverrideType};
use crate::engine::action::ActionList;
use crate::engine::{
    Blackboard, BoardRef, BuffEvent, BuffId, Call, Fp, ObjectPtr, PrecisePeriodicTimer,
};
use crate::parts::effect::{Effect, Index};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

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
pub struct AttributeModifier {
    pub attribute: Attribute,
    pub operation: Operation,
    pub value: Fp,
}

/// What `BattleController::add_buff` puts on a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buff {
    /// One word. Of the buffs of a unit with one key only one acts at a time: that whose modifiers
    /// other than the final scalers have the highest sum, and of those the first.
    pub key: String,
    /// Seconds from the next update of the unit on; `None` lasts until the buff is removed.
    pub lifetime: Option<Fp>,
    pub modifiers: Vec<AttributeModifier>,
    pub flags: Vec<Flag>,
}

/// A buff on its unit, from its creation until it is recycled.
#[derive(Clone)]
pub(crate) struct BuffState {
    pub uid: u32,
    /// Whoever has put it on, who can be gone.
    source: Option<ObjectPtr>,
    /// Of which ability it is (273E264).
    ability: Option<AbilityPtr>,
    pub projectile: Option<ObjectPtr>,
    pub saved: super::attributes::AttributeSnapshot,
    pub shield_mask: Option<u32>,
    pub triggerable: bool,
    pub data: Arc<BuffData>,
    /// 273F370: resolved before OnStart, including for a deferred start.
    pub effect: Option<(Effect, Arc<Index>)>,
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
    /// 274015C, for its `stack`. The attributes that it has are its attributeMask.
    terms: BTreeMap<Attribute, Terms>,
    /// m_abnormalResistance, what each of its stack gives. One of zero is one that it does not have.
    resistances: BTreeMap<Flag, Fp>,
    /// m_canSlowDown.
    slows: bool,
    /// m_isEpBreakBuff.
    breaks: bool,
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
    /// Buff+280: the events whose nodes it runs just now, each within the one before it.
    running: Call<Vec<BuffEvent>>,
    /// m_isBuffBeforeFinishInvoking: a MarkFinish has begun and not yet marked it.
    finishing: Call<bool>,
}

/// Who gives a new buff, what it competes in, and what else of it depends on more than its data.
pub(crate) struct Given {
    pub source: Option<ObjectPtr>,
    pub ability: Option<AbilityPtr>,
    pub projectile: Option<ObjectPtr>,
    pub group: Option<String>,
    /// Whether its unit is an enemy with a mass level of 4 or more, which is off the ground or bound to it for
    /// half the time (_ModifyLifeTimeFinally 273FF20).
    pub heavy: bool,
    /// _InitCanSlowDown 2740A64.
    pub slows: bool,
    /// _InitIsEpBreakBuff 2740B48: whether the break of an element brings a buff with its key.
    pub breaks: bool,
}

impl BuffState {
    /// Buff.Reset 273F160 with the nodes of its `template`. Whatever it is of its `data` and its own
    /// `board`, it reads here, and only its stack reads the board for it again. `source` tells what
    /// its source has of an attribute, if that is there.
    pub fn reset(
        uid: u32,
        given: Given,
        data: &Arc<BuffData>,
        (board, own): (&Blackboard, BoardRef),
        source: impl Fn(Attribute) -> Option<Fp>,
        template: &BuffTemplate,
    ) -> Self {
        let mut lifetime = data.lifetime(board);
        let lifted = [Flag::Levitate, Flag::GroundBound];
        if given.heavy && lifted.iter().any(|&flag| data.masks.has(flag)) {
            lifetime = lifetime / Fp::from(2);
        }
        let remaining = board.number(data.remaining_key()).map(Fp::from_float);
        let mut terms = BTreeMap::new();
        for change in &data.changes {
            let source = change.fetches.then(|| source(change.attribute)).flatten();
            change.load(&mut terms, board, 1, source);
        }
        let (triggers, timer) = data.trigger(board);
        Self {
            uid,
            source: given.source,
            ability: given.ability,
            projectile: given.projectile,
            saved: Default::default(),
            shield_mask: template
                .lists
                .get(&BuffEvent::TakeDamage)
                .and_then(|list| list.nodes().find_map(|n| n.shield_mask())),
            triggerable: triggers > 0,
            data: Arc::clone(data),
            effect: None,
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
            priority: data.priority(board, &terms),
            terms,
            resistances: BTreeMap::new(),
            slows: given.slows,
            breaks: given.breaks,
            group: given.group,
            derived: Vec::new(),
            started: false,
            wanted: false,
            enabled: false,
            late: false,
            finished: false,
            left: false,
            unwanted: false,
            running: Call::default(),
            finishing: Call::default(),
        }
    }
    /// 274133C, including the mask test of 32CF4F4.
    pub fn resistance(&self, flag: Flag) -> Option<Fp> {
        let value = *self.resistances.get(&flag)?;
        Some(if self.enabled {
            value * Fp::from(self.stack)
        } else {
            Fp::from(0)
        })
    }
    /// Buff.get_triggerInterval 273DD44: the first wait only changes the remaining time.
    pub(crate) fn trigger_interval(&self) -> Fp {
        self.timer.period()
    }
    /// Buff.isFinished 273E7E4.
    fn is_finished(&self) -> bool {
        self.finished || self.started && self.lifetime.near(Fp::from(0))
    }
    /// Its place in its group, the first one first (Buff.CompareTo 273ED1C).
    fn rank(&self) -> (Reverse<i32>, u32) {
        (Reverse(self.priority), self.uid)
    }
}

/// OverrideGroup (cs 288909): the buffs of one unit of which one acts. It lasts without any.
#[derive(Clone)]
struct Group {
    /// UID of its creator: unchanged by a rename or ResetWithBuff (274E714).
    id: u32,
    /// The type, m_maxStackCnt and m_maxValidStackCnt are those of whichever buff came first.
    limits: Limits,
    /// By [`BuffState::rank`].
    queue: Vec<u32>,
}

type Groups = super::Dictionary<String, Group>;

/// What a group does with a new buff. Only one that stays joins it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Joined {
    Stays,
    /// It has gone into the stack of this one, whose modifiers can change with it.
    Stacks(u32),
    /// This one goes on instead and takes the entries of its board.
    Assigns(u32),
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
    /// The original key identifies the holder even if the source replaces the effect.
    pub effects: BTreeMap<Effect, (Effect, u32)>,
    /// m_buffs. A UID that is recycled here stands for an invalid pointer.
    list: Vec<u32>,
    /// m_buffUidMap, which [`Self::mapped`] asks.
    uids: BTreeSet<u32>,
    groups: Groups,
    walk: Call<Walk>,
}

impl Buffs {
    /// buffCnt 274D14C: those that have ended count until they are off the list.
    pub fn count(&self) -> usize {
        self.list.len()
    }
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
    pub fn state(&self, uid: u32) -> Option<&BuffState> {
        self.objects.get(&uid)
    }
    pub fn save_attributes(&mut self, uid: u32, snapshot: super::attributes::AttributeSnapshot) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.saved = snapshot;
        }
    }
    pub fn source(&self, uid: u32) -> Option<ObjectPtr> {
        self.objects.get(&uid)?.source
    }
    pub fn ability(&self, uid: u32) -> Option<&AbilityPtr> {
        self.objects.get(&uid)?.ability.as_ref()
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
    /// Buff.isStatusResistable 273D7AC.
    pub fn resistable(&self, uid: u32) -> bool {
        let own = self.objects.get(&uid);
        own.is_some_and(|buff| buff.data.is_resistable())
    }
    /// Whether what slows its unit down also slows its time down.
    pub fn slows(&self, uid: u32) -> bool {
        self.objects.get(&uid).is_some_and(|buff| buff.slows)
    }
    /// Whether its time passes with the recovery from the break of an element.
    pub fn breaks(&self, uid: u32) -> bool {
        self.objects.get(&uid).is_some_and(|buff| buff.breaks)
    }
    /// Attributes.GetAbnormalResistance 2700A14: the sum over those that act. Native keeps it until one of them
    /// changes, which leaves nothing to see.
    pub fn resistance(&self, flag: Flag) -> Fp {
        self.iter()
            .filter_map(|buff| buff.resistance(flag))
            .fold(Fp::from(0), |sum, own| sum + own)
    }
    /// Buff.TryUpdateAbnormalResistance 274145C.
    pub fn set_resistance(&mut self, uid: u32, flag: Flag, value: Fp) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            let own = buff.resistances.entry(flag).or_insert(Fp::from(0));
            if !own.near(value) {
                *own = value;
            }
        }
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
        for group in self.groups.values_mut() {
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
    pub fn is_finishing(&self, uid: u32) -> bool {
        self.objects.get(&uid).is_some_and(|buff| buff.finishing.0)
    }
    /// Sets m_isBuffBeforeFinishInvoking until [`Self::mark`], if it has nodes for that (2741A78).
    pub fn begin_finish(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            let nodes = buff.lists.get(&BuffEvent::BuffBeforeFinish);
            buff.finishing.0 = nodes.is_some_and(|nodes| !nodes.is_empty());
        }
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
            let first = groups.find(|(key, _)| key.starts_with(&shared));
            return Some(first.map_or(shared, |(key, _)| key.clone()));
        };
        let own = format!("{shared}{card}");
        // EnsureOverrideIndependentKey 27545BC: the one that is removed leaves its place.
        if self.groups.get(&own).is_none() {
            if let Some(group) = self.groups.remove(&shared) {
                self.groups.set(own.clone(), group);
            }
        }
        Some(own)
    }
    /// SortedDoubleBufferedBuffList.Add 274C1A4: behind the last one that has no lower event priority.
    pub fn add(&mut self, next: BuffState) {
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
    pub fn has_started(&self, uid: u32) -> bool {
        self.objects.get(&uid).is_some_and(|buff| buff.started)
    }
    pub fn start(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.started = true;
        }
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
            self.groups.set(
                key,
                Group {
                    id: uid,
                    limits,
                    queue,
                },
            );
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
                if first.data.assigns {
                    return Joined::Assigns(first.uid);
                }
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
    /// Buff.GetValue 27410F4: what this one adds to `attribute`, unless it does not act.
    pub fn terms(&self, uid: u32, attribute: Attribute) -> Option<&Terms> {
        let buff = self.objects.get(&uid).filter(|buff| buff.enabled)?;
        buff.terms.get(&attribute)
    }
    /// What Buff.CheckAttributeModifier 274335C compares: the same, whether or not it acts. An attribute that
    /// it leaves alone has the values of 27402D0.
    pub fn raw_terms(&self, uid: u32, attribute: Attribute) -> Option<Terms> {
        let buff = self.objects.get(&uid)?;
        Some(buff.terms.get(&attribute).copied().unwrap_or_default())
    }
    /// The attributes that this one modifies, in ascending order.
    pub fn attributes(&self, uid: u32) -> Vec<Attribute> {
        let buff = self.objects.get(&uid);
        buff.map_or_else(Vec::new, |buff| buff.terms.keys().copied().collect())
    }
    /// What this one does to the flags of its unit.
    pub fn masks(&self, uid: u32) -> Masks {
        let buff = self.objects.get(&uid);
        buff.map_or_else(Masks::default, |buff| buff.data.masks)
    }
    /// Buff._LoadAttributesModifier 274015C once more with its `board`, whether or not it acts, as long as
    /// its whole stack counts (Buff._DoUpdateStack 274227C-88). Returns whether that is so. `source` tells
    /// what its source has of an attribute, if that is there: its own unit can ask it for what is loaded so
    /// far.
    pub fn reload(
        &mut self,
        uid: u32,
        board: &Blackboard,
        source: impl Fn(&Self, Attribute) -> Option<Fp>,
    ) -> bool {
        let Some(buff) = self.objects.get_mut(&uid) else {
            return false;
        };
        let (stack, most) = (buff.stack, buff.most_valid);
        if most >= 0 && stack > most {
            return false;
        }
        buff.terms.clear();
        for change in &Arc::clone(&buff.data).changes {
            let source = change.fetches.then(|| source(self, change.attribute));
            let buff = self.objects.get_mut(&uid).expect("it was there");
            change.load(&mut buff.terms, board, stack, source.flatten());
        }
        true
    }
    /// Buff.set_isEnabled 273E4EC. One that is marked as finished is not enabled again.
    pub fn enable(&mut self, uid: u32, on: bool, stopped: bool) -> Option<bool> {
        let buff = self.objects.get_mut(&uid)?;
        if on && buff.finished {
            return None;
        }
        buff.wanted = on;
        self.reconsider(uid, stopped)
    }
    /// Buff._UpdateIsEnabledIfNotFinished 273E59C, whether a state of its unit has it `stopped` or not. Returns
    /// whether it acts now, if that has changed.
    pub fn reconsider(&mut self, uid: u32, stopped: bool) -> Option<bool> {
        let buff = self.objects.get_mut(&uid)?;
        let on = buff.wanted && !stopped;
        if buff.enabled == on {
            return None;
        }
        buff.enabled = on;
        buff.late |= on;
        Some(on)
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
    /// Those that are not marked yet, each with those derived from it.
    pub fn unmarked(&self) -> Vec<(u32, Vec<BuffId>)> {
        let buffs = self.objects.values().filter(|buff| !buff.finished);
        buffs.map(|buff| (buff.uid, buff.derived.clone())).collect()
    }
    /// 2741AAC.
    pub fn mark(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            (buff.finished, buff.finishing.0) = (true, false);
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
    /// OverrideGroup.Remove 274CC70: its group, if that had it.
    pub fn quit(&mut self, uid: u32) -> Option<String> {
        let key = self.objects.get(&uid)?.group.clone()?;
        let queue = &mut self.groups.get_mut(&key)?.queue;
        queue.remove(queue.iter().position(|&other| other == uid)?);
        Some(key)
    }
    /// Buff._CalculatePriority 2742CE0 with its `board` and what it adds by now.
    pub fn priority(&self, uid: u32, board: &Blackboard) -> Option<i32> {
        let buff = self.objects.get(&uid)?;
        Some(buff.data.priority(board, &buff.terms))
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
    /// 27546F4: the identity of the group currently under this buff's key.
    #[allow(dead_code, reason = "W4 299")]
    pub(crate) fn override_group(&self, uid: u32) -> Option<u32> {
        Some(self.groups.get(self.group(uid)?)?.id)
    }
    /// 274CE2C only extends a finite stack; already counted entries stay as they are.
    #[allow(dead_code, reason = "W4 299")]
    pub(crate) fn extend_stack_limit(&mut self, uid: u32, extra: i32) {
        let Some(key) = self.objects.get(&uid).and_then(|b| b.group.as_deref()) else {
            return;
        };
        let Some(group) = self.groups.get_mut(key) else {
            return;
        };
        let limits = &mut group.limits;
        if limits.kind == OverrideType::Stack && limits.most >= 0 {
            limits.most = limits.most.wrapping_add(extra);
        }
    }
    /// OverrideGroup.stackCnt 274C434.
    pub fn group_stack(&self, group: &str) -> i32 {
        let group = self.groups.get(group);
        let group = group.filter(|group| group.limits.kind == OverrideType::Stack);
        let first = group.and_then(|group| self.objects.get(group.queue.first()?));
        first.map_or(0, |first| first.stack)
    }
    /// OverrideGroup.SetMaxStackCnt 274CE4C: how many a stack takes from now on. Whatever it has stays, unless
    /// this `cuts` it. Returns whether there is such a group, though only one of stacks has a limit.
    pub fn set_most(&mut self, group: &str, most: i32, cuts: bool) -> bool {
        let Some(group) = self.groups.get_mut(group) else {
            return false;
        };
        if group.limits.kind == OverrideType::Stack {
            group.limits.most = most;
            let first = group.queue.first().filter(|_| cuts);
            if let Some(first) = first.and_then(|first| self.objects.get_mut(first)) {
                first.stack = first.stack.min(most);
            }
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
    /// Buff.TryUpdateAttributeModifier 274327C: `new` takes the place of what it adds to this attribute in
    /// this way, whatever its stack, until that changes (27402D0-7C). It is taken as it is, a scaler as a
    /// factor (2742680). Nothing happens if it adds as much already (27434A8). Returns whether its unit has
    /// anything to update, which it has not while the buff does not act (274254C).
    pub fn update_terms(
        &mut self,
        uid: u32,
        attr: Attribute,
        update: impl FnOnce(&mut Terms),
    ) -> bool {
        let Some(buff) = self.objects.get_mut(&uid) else {
            return false;
        };
        let old = buff.terms.get(&attr).copied().unwrap_or_default();
        let mut terms = old;
        update(&mut terms);
        if old.addition.near(terms.addition)
            && old.multiplier.near(terms.multiplier)
            && old.final_addition.near(terms.final_addition)
            && old.final_scaler.near(terms.final_scaler)
        {
            return false;
        }
        buff.terms.insert(attr, terms);
        buff.enabled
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
        self.groups.clear();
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
        // 275BC2C–275BD2C: snapshot the keys to remove in enumeration order.
        let drop: Vec<_> = self
            .groups
            .iter()
            .filter(|(k, _)| !groups.contains(&k.as_str()))
            .map(|(k, _)| k.clone())
            .collect();
        for key in drop {
            self.groups.remove(&key);
        }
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
    pub fn restart_timer(&mut self, uid: u32, period: Fp) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.timer = PrecisePeriodicTimer::new(period);
        }
    }
    /// Buff._ResetTriggerTimer 27416A4: its next update triggers it.
    pub fn reset_timer(&mut self, uid: u32) {
        if let Some(buff) = self.objects.get_mut(&uid) {
            buff.timer.make_ready();
        }
    }
    pub fn begin_trigger(&mut self, uid: u32) -> bool {
        let Some(buff) = self.objects.get_mut(&uid).filter(|b| b.enabled) else {
            return false;
        };
        buff.triggerable = buff.triggers > 1;
        true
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
    /// Buff.SubtractRemainingTime 2743F54, of one that lasts for a time. Returns whether that is over now.
    pub fn shorten(&mut self, uid: u32, by: Fp) -> bool {
        let zero = Fp::from(0);
        let buff = self.objects.get_mut(&uid);
        let limited = |buff: &&mut BuffState| matches!(buff.data.life, LifeType::Limited);
        let Some(buff) = buff.filter(limited) else {
            return false;
        };
        buff.remaining = (buff.remaining - by).max(zero);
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
}

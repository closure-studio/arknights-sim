//! Direct and repeated basic attacks.
use super::hit::{BasicAttack, Marks};
use super::ranged::{RangedKind, Shooting};
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::Snapshot;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{
    BattleController, Fp, InstanceId, Listener, Modifier, ObjectPtr, Routine, Step, UnitEvent,
    wait_for_fixed_seconds, wait_for_fixed_seconds_fp, wait_while_for_fixed_seconds_fp,
};
use crate::entity::{
    AbilityEvent, AbilityRef, Aim, Assignment, Effects, FinishReason, MELEE, MountKind,
    ProjectileData, States, TriggerId,
};
use crate::parts::node::hit::Damage;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct MeleeAttack {
    pub base: BasicAttack,
    pub input_first: bool,
}
/// m_buffProb (3019D18) survives later assignments to the board.
#[derive(Clone, Copy)]
struct BuffChance(f32);
impl AbilityClass for MeleeAttack {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(BuffChance(1.));
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let chance = board.number("buff_prob").unwrap_or(1.);
        b.ability_mut(a).own.get_mut::<BuffChance>().0 = chance;
    }
    fn apply_way(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        MELEE
    }
    fn event_actions(
        &self,
        b: &BattleController,
        a: &AbilityRef,
        event: AbilityEvent,
    ) -> Option<ActionList> {
        if event == AbilityEvent::SpellOn {
            b.basic_actions(a)
        } else {
            None
        }
    }
    fn buffs_apply(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        // 301A6E0, 99EA770: float GE, not the fixed-point comparison.
        let prob = b.ability(a).own.get::<BuffChance>().0;
        prob >= 1. - crate::math::EPS || b.dice(prob)
    }
    /// 301A8A8, after the unconditional tail replacement of 26946AC.
    fn update_targets(&self, b: &mut BattleController, a: &AbilityRef, refresh: bool) -> bool {
        let found = self.base.update_targets(b, a, refresh);
        if self.input_first {
            let cast = &mut b.ability_mut(a).cast;
            if let Some(i) = cast.targets.iter().position(|&p| Some(p) == cast.input) {
                cast.targets[..=i].rotate_right(1);
            }
        }
        found
    }
}

/// APPLY_TO_HAMMER_SUBCLASS_MAIN_TARGET and APPLY_TO_HAMMER_SUBCLASS_SPLASH_TARGET, of the shared flags.
const MAIN: u32 = 0x80000;
const SPLASH: u32 = 0x100000;
/// MeleeAttackWithSplashDmg: who is not the input target takes hits of another scale.
#[derive(Debug)]
pub(crate) struct SplashMelee {
    pub base: MeleeAttack,
    pub scale: f32,
    pub key: String,
    /// `_interruptSpellIfInputTargetDead`
    pub needs_input: bool,
    pub main_buffs: BuffList,
    pub splash_buffs: BuffList,
}
/// m_actionsToSplashTargets.
#[derive(Clone, Default)]
struct Splash(Option<ActionList>);
impl AbilityClass for SplashMelee {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        // 301B5C0
        own.add(Marks(MAIN));
        own.add(Splash::default());
    }
    /// 301AECC, whatever `_useDynamicAttackType` says.
    fn dynamic_type(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let scale = b.fp(Some(&b.ability(a).board), &self.key, self.scale);
        // 301B510
        let list = self.base.base.splash(b, a, scale, SPLASH);
        b.ability_mut(a).own.get_mut::<Splash>().0 = Some(list);
    }
    /// 301B958
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, effects: &Effects) -> bool {
        if self.needs_input && !b.input_target(a).is_some_and(|id| b.alive(id)) {
            return false;
        }
        self.base.cast_on_targets(b, a, effects)
    }
    /// 301BA50 passes on neither the actions nor the buffs that it is given.
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        let (actions, buffs) = if target == b.input_target(a) {
            (b.event_actions(a, AbilityEvent::SpellOn), &self.main_buffs)
        } else {
            let splash = b.ability(a).own.get::<Splash>().0.clone();
            (splash, &self.splash_buffs)
        };
        let own = Effects {
            actions,
            buffs: buffs.clone(),
            attachments: effects.attachments,
        };
        self.base.cast_on_target(b, a, target, &own);
    }
}

/// ChannelingMeleeAttack repeats its spell for as long as its duration has time left.
#[derive(Debug)]
pub(crate) struct Channeling {
    pub base: MeleeAttack,
    pub delta: f32,
    /// `_postDelayChecker`: what must be left for another spell.
    pub least: Fp,
    /// `_enableUpdateCooldown`
    pub retimed: bool,
    /// `_specifiedPredelay`
    pub own_pre: bool,
}
#[derive(Clone, Default)]
struct Channel {
    duration: Fp,
    delta: Fp,
    cast: Fp,
}
fn channel<'a>(b: &'a BattleController, a: &AbilityRef) -> &'a Channel {
    b.ability(a).own.get()
}
impl AbilityClass for Channeling {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Channel::default());
    }
    /// 3019AAC: without an entry it keeps the duration that it has.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let duration = board.number("duration").map(Fp::from_float);
        let delta = Fp::from_float(board.number("interval").unwrap_or(self.delta));
        let own = b.ability_mut(a).own.get_mut::<Channel>();
        own.duration = duration.unwrap_or(own.duration);
        own.delta = delta;
    }
    fn cooldown(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        channel(b, a).duration
    }
    fn duration(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        channel(b, a).duration
    }
    /// 3019F44
    fn pre_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        if self.own_pre {
            return b.fp(Some(&b.ability(a).board), "first_trigger_interval", 0.);
        }
        self.base.pre_delay(b, a)
    }
    /// 301A0B8 notes the time before whoever hears of the start can change it.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        let now = b.fixed_play_time();
        b.ability_mut(a).own.get_mut::<Channel>().cast = now;
        self.base.cast_start(b, a);
    }
    /// 301A150: the timer gets the same period twice.
    fn update_cooldown(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        period: Fp,
        wait: bool,
        keep: bool,
    ) {
        self.base.update_cooldown(b, a, period, wait, keep);
        if self.retimed {
            b.ability_mut(a).own.get_mut::<Channel>().duration = period;
        }
    }
    /// 301A3A4
    fn wait_segment(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        wait_for_fixed_seconds_fp(channel(b, a).delta)
    }
    /// 3019D38
    fn another_spell(&self, b: &mut BattleController, a: &AbilityRef, _: i32) -> bool {
        let own = channel(b, a);
        !b.ability(a).cast.attack_finished
            && own.duration - (b.fixed_play_time() - own.cast) > self.least
    }
}

/// MultiMeleeAttack 301C158/301CBFC/301CDC8 and MultiRangedAttack 302FF00/3030C8C/3030E7C.
#[derive(Debug)]
pub(super) struct SplitAttack(pub MultiAttack);

#[derive(Clone, Default)]
struct Splitter {
    divisor: Option<Fp>,
    node: Option<Damage>,
    cached: Vec<(ObjectPtr, Modifier)>,
    prepared: Modifier,
}
impl AbilityClass for SplitAttack {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, own: &mut States) {
        self.0.init_state(own);
        own.add(Splitter::default());
    }
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        self.0.attach(b, a, owner, dummy);
        // 3035320 returns no event actions. 29D30AC restores the ranged list before 302C9DC creates the shot.
        let melee = b.apply_way(a) == MELEE;
        let node = b.install_split_hit(
            a,
            melee.then(|| Arc::new(ApplySplit) as Arc<dyn ActionNode>),
        );
        let own = &mut b.ability_mut(a).own;
        let extra = own.get::<Sequence>().extra;
        let split = own.get_mut::<Splitter>();
        // 301C1E8: Reset rebinds the node but does not recreate the splitter.
        split.divisor.get_or_insert_with(|| Fp::from(extra + 1));
        split.node = Some(node);
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        self.0.cast_start(b, a);
        b.ability_mut(a).own.get_mut::<Splitter>().cached.clear();
    }
    fn apply_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        let Some(id) = target else { return };
        let ptr = ObjectPtr::new(b, id);
        let ability = b.ability(a);
        let first = ability.cast.spells == 0;
        let split = ability.own.get::<Splitter>();
        let mut hit = if let Some((_, hit)) = split.cached.iter().find(|(key, _)| *key == ptr) {
            hit.clone()
        } else {
            // 29D28FC, 29D08CC: divide the final modifier, not ATK or the attack scale.
            let divisor = split.divisor.expect("attached splitter");
            let node = split.node.clone().expect("attached damage node");
            let Some(source) = ability.owner.lock(b) else {
                return;
            };
            let Some(mut hit) = node.calculate(b, Some(source), id, b.input_target(a)) else {
                return;
            };
            hit.set_value(hit.value() / divisor);
            b.ability_mut(a)
                .own
                .get_mut::<Splitter>()
                .cached
                .push((ptr, hit.clone()));
            hit
        };
        hit.ignore_for_sp |= !first;
        b.ability_mut(a).own.get_mut::<Splitter>().prepared = hit;
        self.0.apply_on_target(b, a, target, effects);
    }
}

/// ApplyModifier.Execute 327670C. The node is shared; each application starts from an unmodified copy.
#[derive(Debug)]
struct ApplySplit;
impl ActionNode for ApplySplit {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(_), Some(target), Some(a)) = (s.source, s.target, &s.ability) else {
            return false;
        };
        let mut hit = b.ability(a).own.get::<Splitter>().prepared.clone();
        b.apply_modifier(target, &mut hit, false)
    }
}

/// What the spells of a MultiRangedAttack shoot, and from where.
#[derive(Clone, Debug)]
pub(crate) struct Several {
    /// `_additionalProjectiles`, or `_additionalProjectile` alone: of the second spell and those after it.
    pub later: Vec<Arc<ProjectileData>>,
    /// `_hookTheLastProjectile`.
    pub last: Option<Arc<ProjectileData>>,
    /// `_mountPointGroup`: one for each of the first spells.
    pub mounts: Vec<MountKind>,
    /// `_castToFirstRoundTargetLocationsAtProjectileBirth`.
    pub first_places: bool,
}
impl RangedKind for Several {
    fn first_places(&self) -> bool {
        self.first_places
    }
    /// 30314A0. The last of the list goes for all that come after it (303158C).
    fn shot(&self, b: &BattleController, a: &AbilityRef, own: &Shooting) -> Arc<ProjectileData> {
        let own_shot = &own.shot;
        let (spells, extra) = (
            b.ability(a).cast.spells,
            b.ability(a).own.get::<Sequence>().extra,
        );
        if let Some(last) = self.last.as_ref().filter(|_| spells == extra) {
            return last.clone();
        }
        let later = (spells as usize).checked_sub(1);
        let later = later.and_then(|index| self.later.get(index).or(self.later.last()));
        later.unwrap_or(own_shot).clone()
    }
    /// 3030FE4: a spell with a point of its own leaves out 302D0CC, so nobody hears of its projectile.
    fn create(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        own: &Shooting,
        target: Aim,
    ) -> Option<InstanceId> {
        let data = self.shot(b, a, own);
        let Some(&mount) = self.mounts.get(b.ability(a).cast.spells as usize) else {
            return own.create(b, a, &data, target);
        };
        b.launch(Launch {
            data: &data,
            from: Origin::Ability(a.clone()),
            start: b.aim_at(b.ability_owner(a), mount),
            target,
        })
    }
}

#[derive(Debug)]
pub(crate) struct Refresh {
    pub enabled: bool,
    pub trigger: Option<TriggerId>,
}
impl Refresh {
    /// Makes whom the trigger finds the input target. There can be no trigger, and it can find nobody.
    fn search(&self, b: &mut BattleController, a: &AbilityRef) -> Option<Option<InstanceId>> {
        if !self.enabled {
            return None;
        }
        let id = b.ability_owner(a);
        let trigger = match self.trigger {
            None => b.attack_trigger(id),
            Some(t) => Some(b.unit(id).triggers[t.0].clone()),
        }?;
        b.search_trigger(&trigger, false);
        let found = b.trigger_target(&trigger);
        if let Some(target) = found {
            let input = ObjectPtr::new(b, target);
            let point = b.ability_position(target);
            let cast = &mut b.ability_mut(a).cast;
            (cast.input, cast.point) = (Some(input), point);
        }
        Some(found)
    }
}
#[derive(Debug)]
pub(crate) struct MultiAttack {
    pub refresh_target: Option<Refresh>,
    pub base: Arc<dyn AbilityClass>,
    pub additional: i32,
    pub delta: f32,
    pub events: bool,
    pub first_actions: bool,
    pub first_buffs: bool,
    pub last_buffs: bool,
    pub single_after_first: bool,
    pub refresh_times: bool,
    pub refresh_check: bool,
    pub wait_attack: bool,
    pub min_post: Fp,
}
#[derive(Clone, Default)]
struct Sequence {
    extra: i32,
    interval: f32,
    received: i32,
    consumed: i32,
    fed: bool,
}
impl MultiAttack {
    fn read(&self, b: &mut BattleController, a: &AbilityRef) {
        let board = b.board(Some(&b.ability(a).board));
        let extra = board
            .int("times")
            .map_or(self.additional, |n| n.saturating_sub(1).max(0));
        let interval = board.number("hit_interval").unwrap_or(self.delta);
        let own = b.ability_mut(a).own.get_mut::<Sequence>();
        (own.extra, own.interval) = (extra, interval);
    }
    fn refresh(&self, b: &mut BattleController, a: &AbilityRef) {
        if let Some(n) = b.board(Some(&b.ability(a).board)).int("times") {
            b.ability_mut(a).own.get_mut::<Sequence>().extra = n.saturating_sub(1).max(0);
        }
    }
    /// MultiEventListener 2C04878: a burst before the next resume must not lose events.
    fn next_event(&self, b: &BattleController, a: &AbilityRef) -> Routine {
        let me = a.clone();
        let limit = b.ability(a).cast.duration;
        let mut start = true;
        Routine::new(move |b| {
            if std::mem::take(&mut start) {
                let a = me.clone();
                return Step::Child(wait_while_for_fixed_seconds_fp(
                    move |b| {
                        let state = b.ability(&a).own.get::<Sequence>();
                        state.received <= state.consumed
                    },
                    limit,
                ));
            }
            b.ability_mut(&me).own.get_mut::<Sequence>().consumed += 1;
            Step::Done
        })
    }
}
/// MultiRangedAttackWithResetSpellCnt.
#[derive(Debug)]
pub(crate) struct ResetSpells(pub Arc<dyn AbilityClass>);
impl AbilityClass for ResetSpells {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(self.0.as_ref())
    }
    /// 303218C: after the callbacks of the base, and only if a cast has ended.
    fn finish_cast(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        reason: FinishReason,
        reset: bool,
    ) -> bool {
        let done = self.0.finish_cast(b, a, reason, reset);
        if done {
            b.ability_mut(a).cast.spells = 0;
        }
        done
    }
}
impl AbilityClass for MultiAttack {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(self.base.as_ref())
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Sequence::default());
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        self.read(b, a);
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        if self.refresh_times {
            self.refresh(b, a);
        }
        b.ability_mut(a).own.get_mut::<Sequence>().fed = false;
        if self.events {
            let id = b.ability_owner(a);
            let state = b.ability_mut(a).own.get_mut::<Sequence>();
            (state.received, state.consumed) = (0, 0);
            if !b
                .ability(a)
                .subscriptions
                .iter()
                .any(|(event, _)| *event == UnitEvent::Attack)
            {
                let me = a.clone();
                let listener: Listener = Arc::new(move |b, _| {
                    b.ability_mut(&me).own.get_mut::<Sequence>().received += 1
                });
                b.unit_mut(id)
                    .events
                    .listen(UnitEvent::Attack, false, &listener);
                b.ability_mut(a)
                    .subscriptions
                    .push((UnitEvent::Attack, listener));
            }
        }
        self.base.cast_start(b, a);
    }
    fn wait_predelay(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        let pre = self.base.wait_predelay(b, a);
        if !self.events || !self.wait_attack {
            return pre;
        }
        let me = a.clone();
        let mut pre = Some(pre);
        Routine::new(move |b| {
            if let Some(pre) = pre.take() {
                return Step::Child(pre);
            }
            b.ability_mut(&me).own.get_mut::<Sequence>().consumed += 1;
            Step::Done
        })
    }
    fn wait_segment(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        if self.events {
            return self.next_event(b, a);
        }
        let dt = b.ability(a).own.get::<Sequence>().interval * b.anim_scale(a);
        wait_for_fixed_seconds(dt)
    }
    fn post_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        self.base.post_delay(b, a).max(self.min_post)
    }
    fn another_spell(&self, b: &mut BattleController, a: &AbilityRef, count: i32) -> bool {
        if self.refresh_check {
            self.refresh(b, a);
        }
        if self
            .refresh_target
            .as_ref()
            .is_some_and(|refresh| refresh.search(b, a) == Some(None))
        {
            return false;
        }
        if b.ability(a).own.get::<Sequence>().extra < count {
            return false;
        }
        if self.single_after_first && count > 0 {
            let alive = b.input_target(a).is_some_and(|id| b.alive(id));
            let cast = &mut b.ability_mut(a).cast;
            cast.targets.clear();
            if alive {
                cast.targets.extend(cast.input);
            }
            return alive;
        }
        true
    }
    fn active_buffs(&self, b: &BattleController, a: &AbilityRef) -> BuffList {
        let own = b.ability(a);
        if (self.first_buffs && own.cast.spells != 0)
            || (self.last_buffs && own.cast.spells != own.own.get::<Sequence>().extra)
        {
            return Arc::default();
        }
        self.base.active_buffs(b, a)
    }
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        if self.first_actions
            && std::mem::replace(&mut b.ability_mut(a).own.get_mut::<Sequence>().fed, true)
        {
            return None;
        }
        self.base.shot_actions(b, a, event)
    }
}

/// MultiMeleeAttackWithSplashDmg looks for its input target before each spell and goes on without one if it may.
#[derive(Debug)]
pub(crate) struct MultiSplash {
    /// Its own `refresh_target` stays empty: that one keeps an input target that is lost.
    pub base: MultiAttack,
    pub refresh_target: Option<Refresh>,
}
impl MultiSplash {
    /// Whether there is an input target, or nobody looked for one.
    fn search(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let refresh = self.refresh_target.as_ref();
        let lost = refresh.and_then(|refresh| refresh.search(b, a)) == Some(None);
        if lost {
            let cast = &mut b.ability_mut(a).cast;
            (cast.input, cast.point) = (None, (0., 0.));
        }
        !lost
    }
}
impl AbilityClass for MultiSplash {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    /// 301D5FC
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        if let Some(t) = self.refresh_target.as_ref().and_then(|r| r.trigger) {
            let trigger = b.unit(owner).triggers[t.0].clone();
            b.bind_trigger(&trigger, &b.targeting(a));
        }
    }
    /// 301E32C
    fn another_spell(&self, b: &mut BattleController, a: &AbilityRef, count: i32) -> bool {
        let more = self.base.another_spell(b, a, count);
        (self.search(b, a) || b.allows_no_target(a)) && more
    }
    /// 301E7C4
    fn update_targets(&self, b: &mut BattleController, a: &AbilityRef, refresh: bool) -> bool {
        self.search(b, a);
        self.base.update_targets(b, a, refresh)
    }
}

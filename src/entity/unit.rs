use super::ability::{
    Ability, AbilityData, AbilityGroup, AbilityId, Attack, DamageType, Grouping, Mode, Playing,
    Replacement, Selector, Trigger, TriggerId,
};
use super::attributes::{
    Attribute, Attributes, Panel, attack_time, ep_period, hp_period, sp_period,
};
use super::buff::Buffs;
use super::element::Elements;
use super::flags::{Flag, Masks, Provider, SLEEPING, flags_in};
use super::muzzle::{Graphic, Pose, Turn};
use super::skill::Skill;
use super::sp::Sp;
use crate::engine::context::AttackInfo;
use crate::engine::{
    BattleEvent, BuffId, EventPool, Fp, FrameTicker, InstanceId, Listener, ObjectPtr,
    PeriodicTicker, PlayerSide, PrecisePeriodicTimer, TweenId, UnitEvent, UnitTweens,
};
use crate::math::{EPS, Vec2, norm};
use crate::read::LoadError;
use crate::stage::SpConfig;
use std::cmp::Ordering;
use std::sync::Arc;

/// What a unit needs to be found and hit.
#[derive(Clone, Copy)]
pub(crate) struct Body {
    pub radius: f32,
    pub graphic: Graphic,
    /// Half of `_switchTime`, the time a turn takes.
    pub half_turn: Fp,
    /// The baked mount point where shots arrive: that of the front, then that of the back.
    pub hit: [[f32; 3]; 2],
}
/// What the prefab configures for combat.
#[derive(Clone)]
pub(crate) struct Combat {
    pub body: Body,
    /// One per distinct path ID over all modes, which refer to them by index.
    pub abilities: Vec<AbilityData>,
    pub triggers: Vec<Selector>,
    pub modes: Vec<ModeEntry>,
    /// `defaultModeIndex` 2B5A710, the entry that a unit starts in.
    pub default_mode: usize,
    /// The ability of a CastSkill, which is attached in every mode.
    pub strike: Option<AbilityId>,
    /// The abilities of `_commonAbilities` and of the talents that a node casts, and the children of a
    /// group that is `strike`. They are attached in every mode, and none is an attack.
    pub commons: Vec<AbilityId>,
    /// The side its graphic faces until it is turned.
    pub left: bool,
}
/// One entry of `_modes`.
#[derive(Clone)]
pub(crate) struct ModeEntry {
    /// Entries with the same one are the same mode.
    pub path_id: i64,
    /// Why a run cannot execute the mode, which is never the case for the first entry and the one
    /// that a unit starts in.
    pub slots: Result<Mode, Refusal>,
}
/// Why a run cannot execute a mode.
#[derive(Clone, Debug)]
pub(crate) struct Refusal(pub Arc<LoadError>);
/// It is plain text about the export, without the foreign cause that a `Failure::Syntax` carries,
/// and nothing changes it, so a panic cannot leave it half-changed.
impl std::panic::UnwindSafe for Refusal {}
impl std::panic::RefUnwindSafe for Refusal {}

/// BObject.sideType: one side, never a selector or block mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BattleSide {
    Ally,
    Enemy,
    Neutral,
}
#[derive(Clone)]
pub(crate) struct Unit {
    pub attributes: Attributes,
    pub hp: Fp,
    /// Entity.m_hpRecoverTimer: a point of HP each time.
    pub recovery: PrecisePeriodicTimer,
    /// Entity.m_es: the shield, which takes a loss of HP first.
    pub es: Fp,
    /// Character.m_maxEsRatio: how much of the maximum HP that can be.
    pub max_es_ratio: Fp,
    /// Entity.minusHp: how much it owes beyond its last point of HP, up to this share of the maximum.
    pub minus_hp: Fp,
    pub max_minus_hp_ratio: Fp,
    pub ep: Elements,
    /// Consts.ENEMY_EXTRA_EP by the level of the enemy, which its attribute does not have (2B7AADC).
    extra_ep: Fp,
    pub sp: Sp,
    pub player_side: PlayerSide,
    pub side: BattleSide,
    /// `None` without a squad.
    pub body: Option<Body>,
    pub abilities: Vec<Ability>,
    pub triggers: Vec<Trigger>,
    /// Without a squad, only an empty mode 0.
    pub modes: Vec<ModeEntry>,
    /// Index of the current mode. Its abilities are attached, and `replacement`.
    pub mode: usize,
    /// The mode that it returns to when a buff no longer holds another one (2BC7A80).
    pub default_mode: usize,
    /// Character +3E0: the attack of the skill that stands in for the one of the mode.
    pub replacement: Option<Replacement>,
    /// As [`Combat::strike`].
    pub strike: Option<AbilityId>,
    /// As [`Combat::commons`].
    pub commons: Vec<AbilityId>,
    pub buffs: Buffs,
    /// Entity.m_eventPool.
    pub events: EventPool<UnitEvent>,
    pub playing: Option<Playing>,
    /// Where it was last told to face (m_currentLOrR, m_currentUOrD); [`Self::pose`] is what shows.
    pub left: bool,
    pub back: bool,
    /// m_firstTouch: no direction has reached its FaceSwitcher.
    unturned: bool,
    /// Entity.faceTo +8C, where it was last told to look.
    pub face_to: Vec2,
    turn: Option<(Turn, TweenId)>,
}

impl Unit {
    pub(crate) const FINISHED: i32 = -1;

    /// What it has of `attribute` now.
    pub fn get(&self, attribute: Attribute) -> Fp {
        self.attributes.get(attribute, &self.buffs)
    }
    /// Attributes.GetValueRoundToInt 2700408.
    pub fn int(&self, attribute: Attribute) -> i32 {
        self.get(attribute).round().as_int()
    }
    pub fn attack_time(&self) -> Fp {
        attack_time(|own| self.get(own))
    }
    pub fn max_hp(&self) -> Fp {
        self.get(Attribute::MaxHp)
    }
    pub fn atk(&self) -> Fp {
        self.get(Attribute::Atk)
    }
    /// Character.maxEs 2B5AC84. Any other unit has no ratio, and none (27B3C58).
    pub fn max_es(&self) -> Fp {
        self.max_hp() * self.max_es_ratio.max(Fp::from(0))
    }
    /// Entity.maxMinusHp 27B35BC.
    pub fn max_minus_hp(&self) -> Fp {
        self.max_hp() * self.max_minus_hp_ratio
    }
    /// Entity.maxEp 27B39F4, Enemy 2B7A9E4: the most that there can be of each element.
    pub fn max_ep(&self) -> Fp {
        self.get(Attribute::MaxEp) + self.extra_ep
    }
    /// Gives an enemy the `extra` of its level as it is made.
    pub fn extend_ep(&mut self, extra: i32) {
        self.extra_ep = Fp::from(extra);
        self.ep.fill(self.max_ep());
    }
    /// CalculateElementDamage 2735870: what is left of a damage to an element.
    pub fn resisted_element(&self, damage: Fp) -> Fp {
        let (zero, one) = (Fp::from(0), Fp::from(1));
        let resistance = self.get(Attribute::EpResistance).max(zero);
        let rest = one - resistance * Fp::from_float(0.01);
        (damage * rest.max(zero)).max(damage * Fp::from_float(0.05))
    }
    /// CalculateDamageInternal 2735018 with what `source` penetrates (2734E08, 2734F10).
    pub fn calculate(&self, info: &AttackInfo, source: Option<&Self>) -> Fp {
        let (zero, one) = (Fp::from(0), Fp::from(1));
        let atk = info.final_atk();
        let floor = atk * Fp::from_float(0.05);
        let of_source = |own| source.map_or(zero, |source| source.get(own));
        let left = |own, fixed, share| {
            (self.get(own) - of_source(fixed)).max(zero) * (one - of_source(share))
        };
        let percent = |resistance| {
            let rest = (Fp::from(100) - resistance).max(zero);
            (atk * rest * Fp::from_float(0.01)).max(floor)
        };
        use Attribute::*;
        match info.damage.expect("the attack has a DamageType (2735474)") {
            DamageType::Physical => (atk - left(Def, DefPenetrateFixed, DefPenetrate)).max(floor),
            DamageType::Arts => percent(left(Res, ResPenetrateFixed, ResPenetrate)),
            DamageType::Element => percent(self.get(EpDamageResistance).max(zero)),
            // Nothing of the target reduces it (27350CC).
            DamageType::Pure | DamageType::Heal => atk,
        }
    }
    /// The part of Entity.alive that asks for HP (27AEF5C). It is more than what kills: exactly the
    /// tolerance is neither dead nor alive.
    pub fn has_hp(&self) -> bool {
        self.hp.above(Fp::from(0))
    }
    /// Lets the buff of a talent, which has just come, act, or whichever of its group does instead.
    pub fn mount(&mut self, uid: u32) {
        let Some(group) = self.buffs.group(uid).map(str::to_owned) else {
            self.enable_early(uid, true);
            return;
        };
        let mut at = 0;
        while let Some(uid) = self.buffs.queued(&group, at) {
            self.enable_early(uid, at == 0);
            at += 1;
        }
    }
    fn enable_early(&mut self, uid: u32, on: bool) {
        // Its nodes would not find the unit yet, so loading refuses them.
        if let Some(on) = self.enable(uid, on) {
            self.modify(uid, on);
        }
    }
    /// Buff.set_isEnabled 273E4EC of the buff `uid`. Returns whether it acts now, if that has changed.
    pub fn enable(&mut self, uid: u32, on: bool) -> Option<bool> {
        let stopped = self.stops(uid);
        self.buffs.enable(uid, on, stopped)
    }
    /// 2744700-28: whether its state stops the buff `uid` or no longer does so.
    pub fn reconsider(&mut self, uid: u32) -> Option<bool> {
        let stopped = self.stops(uid);
        self.buffs.reconsider(uid, stopped)
    }
    /// The five questions of Buff._UpdateIsEnabledIfNotFinished 273E59C.
    fn stops(&self, uid: u32) -> bool {
        let stoppers = self.buffs.data(uid).map_or(0, |data| data.stoppers);
        flags_in(stoppers).any(|flag| match flag {
            Flag::Stunned => self.stunned(),
            Flag::Levitate => self.attributes.flags.levitates(),
            Flag::GroundBound => self.attributes.flags.is_ground_bound(),
            flag => self.has(flag),
        })
    }
    /// The questions of BuffContainer.NewBuff 274D45C before there is a buff with these `masks`: whether an
    /// anti keeps it away (274DC2C), whether the unit can leave the ground (274DE1C) or be bound to it
    /// (274E00C), and what it has against the `source`. An enemy `walks` by itself or flies, and no one else
    /// does either.
    pub fn takes(&self, masks: &Masks, walks: Option<bool>, source: Option<&Unit>) -> bool {
        let (levitates, bound) = (self.has(Flag::Levitate), self.has(Flag::GroundBound));
        let leaves = |walks| (walks || bound) && (!levitates || masks.has(Flag::ForceLevitate));
        let lands = |walks: bool| (!walks || levitates) && !bound;
        let cancels = |source: &Unit| source.has(Flag::BuffAddCanBeCanceledIfDefense);
        let refused = self.attributes.flags.wards_off(masks.flags)
            || masks.has(Flag::Levitate) && !walks.is_some_and(leaves)
            || masks.has(Flag::GroundBound) && !walks.is_some_and(lands)
            || source.is_some_and(cancels) && self.has(Flag::DefenseBuffAddIfCancelableBuff);
        !refused
    }
    /// Buff._PreprocessDeltaTime 27448A0: how much of its time the buff `uid` loses in an update of `dt`. The
    /// highest resistance to any of its own flags counts (274AA64), and below zero none.
    pub fn buff_time(&self, uid: u32, mut dt: Fp) -> Fp {
        if self.buffs.resistable(uid) {
            let flags = flags_in(self.buffs.masks(uid).flags);
            let resistances = flags.map(|flag| self.buffs.resistance(flag));
            let rest = Fp::from(1) - resistances.fold(Fp::from(0), Fp::max);
            let rest = self.get(Attribute::OneMinusStatusResistance) * rest;
            dt = dt / rest.max(Fp::from_float(0.001));
        }
        if self.buffs.breaks(uid) {
            dt = dt * self.get(Attribute::EpBreakRecoverSpeed);
        }
        if self.buffs.slows(uid) {
            dt = dt * self.get(Attribute::SlowDown);
        }
        dt
    }
    /// The buff `uid` acts from now on, or does so no more: whatever it modifies changes. The unit is not
    /// on the field yet. Entity.Init 27BCA6C writes the HP only after the last change (27BD0E8), as those of
    /// its modified maximum: a unit with full HP keeps them full here, which is at least 1. So none is an
    /// attempt to leave it none.
    fn modify(&mut self, uid: u32, on: bool) {
        let (masks, attributes) = (self.buffs.masks(uid), self.buffs.attributes(uid));
        match on {
            true => self.attributes.flags.add(Provider::Buff(uid), &masks),
            false => self.attributes.flags.remove(Provider::Buff(uid), &masks),
        }
        for &attribute in &attributes {
            match on {
                true => self.attributes.add(attribute, uid),
                false => self.attributes.remove(attribute, uid),
            }
        }
        for attribute in attributes {
            self.attributes.mark(attribute);
            self.changed(attribute);
        }
    }
    /// The stack of the buff `uid` has changed, before the unit is on the field.
    pub fn restacked(&mut self, uid: u32) {
        let attributes = self.buffs.attributes(uid);
        for &attribute in &attributes {
            self.attributes.mark(attribute);
        }
        for attribute in attributes {
            self.changed(attribute);
        }
    }
    /// What follows for a unit that is not on the field yet.
    fn changed(&mut self, attribute: Attribute) {
        match attribute {
            Attribute::MaxHp => self.hp = self.rescaled_hp(),
            Attribute::MaxEp => self.ep.fill(self.max_ep()),
            _ => {}
        }
        self.react(attribute);
    }
    /// Attributes.GetAbnormalFlag 2700480.
    pub fn has(&self, flag: Flag) -> bool {
        self.attributes.flags.has(flag)
    }
    /// Entity.isStunned 27B1394.
    pub fn stunned(&self) -> bool {
        self.has(Flag::Stunned) || self.has(Flag::StunnedNoAmplifyDamage)
    }
    /// Entity.isDisarmed 27B1714.
    fn disarmed(&self) -> bool {
        self.has(Flag::ForceDisarmed) || self.has(Flag::Disarmed) && !self.has(Flag::Invincible)
    }
    /// Entity.canUseAtkOrCbt 27B167C.
    pub fn can_attack(&self) -> bool {
        !self.stunned() && !self.disarmed()
    }
    /// isTargetFreeWithImmuneFlag 27B51B8 for one that does not sleep.
    pub fn is_target_free_awake(&self) -> bool {
        use Flag::{Invincible, Invisible, TargetFree, TowerTargetFree};
        let hides = |flag| self.attributes.flags.has_beside(flag, SLEEPING);
        [TargetFree, Invincible, Invisible, TowerTargetFree]
            .into_iter()
            .any(hides)
    }
    /// Whether it holds no enemy: Character.OnTick 2B68DA4-B8, SearchBlockee 2BB1640-64.
    pub fn blocks_none(&self) -> bool {
        self.has(Flag::BlockFree) || self.stunned()
    }
    /// The HP that keep their share of the maximum that was read last (27C3B28-78).
    pub fn rescaled_hp(&self) -> Fp {
        let old = self.attributes.cached(Attribute::MaxHp);
        self.hp / old * self.max_hp()
    }
    /// The part of Entity.OnAttributeDirty 27C383C that concerns nobody else, after a change of
    /// `attribute`, even to the same value.
    pub fn react(&mut self, attribute: Attribute) {
        match attribute {
            Attribute::MaxHp | Attribute::HpRecovery | Attribute::HpRecoveryByMaxHp => {
                self.retime_recovery();
            }
            // One goes on into the other (27C39CC).
            Attribute::MaxEp | Attribute::EpRecovery => {
                let period = ep_period(|own| self.get(own));
                self.ep.timer.retime(period);
            }
            Attribute::AttackSpeed | Attribute::BaseAttackTime => {
                for ability in self.attached() {
                    let attack_time = self.attack_time();
                    self.abilities[ability.0].retime(attack_time);
                }
            }
            // Read where they are used.
            _ => {}
        }
    }
    /// Gives it the SP of its skill as it is made, before it has any buff.
    pub fn start_sp(&mut self, data: &SpConfig) {
        self.sp = Sp::new(Some(data), self.sp_period());
    }
    pub fn sp_period(&self) -> Fp {
        sp_period(|own| self.get(own))
    }
    /// 27C3BB8-C38.
    fn retime_recovery(&mut self) {
        let period = hp_period(|own| self.get(own));
        self.recovery.retime(period);
    }
    /// Whether an end animation follows the clips of an attack in a mode that can become current.
    pub fn has_end_animation(&self) -> bool {
        let mut modes = self.modes.iter().filter_map(|m| m.slots.as_ref().ok());
        modes.any(|mode| {
            let mut abilities = mode.abilities();
            abilities.any(|ability| self.abilities[ability.0].attack.ends())
        })
    }
    pub fn new(
        panel: Panel,
        player_side: PlayerSide,
        side: BattleSide,
        combat: Option<Combat>,
    ) -> Self {
        let (body, abilities, triggers, modes, mode, strike, commons, left) = match combat {
            Some(c) => (
                Some(c.body),
                c.abilities,
                c.triggers,
                c.modes,
                c.default_mode,
                c.strike,
                c.commons,
                c.left,
            ),
            None => {
                let empty = ModeEntry {
                    path_id: 0,
                    slots: Ok(Mode::default()),
                };
                (None, vec![], vec![], vec![empty], 0, None, vec![], false)
            }
        };
        let abilities = abilities.into_iter();
        let trigger = |selector| Trigger {
            selector,
            ticker: FrameTicker::new(Trigger::SEARCH_TARGET_TICK),
        };
        let get = |own| panel.get(own);
        let attack_time = attack_time(get);
        Self {
            hp: get(Attribute::MaxHp),
            recovery: PrecisePeriodicTimer::new(hp_period(get)),
            es: Fp::from(0),
            max_es_ratio: Fp::from(0),
            minus_hp: Fp::from(0),
            max_minus_hp_ratio: Fp::from(0),
            ep: Elements::new(get(Attribute::MaxEp), ep_period(get)),
            extra_ep: Fp::from(0),
            sp: Sp::new(None, sp_period(get)),
            player_side,
            side,
            body,
            abilities: abilities.map(|a| Ability::new(a, attack_time)).collect(),
            attributes: Attributes::new(panel),
            triggers: triggers.into_iter().map(trigger).collect(),
            modes,
            mode,
            default_mode: mode,
            replacement: None,
            strike,
            commons,
            buffs: Buffs::default(),
            events: EventPool::default(),
            playing: None,
            left,
            back: false,
            unturned: true,
            face_to: Default::default(),
            turn: None,
        }
    }
    /// `_UpdateCooldownFromSubAbilities` of each group, of the cooldowns that its children have in
    /// DoSetData, before they attach: the sum in a sequence (3068804) and the longest in parallel
    /// (30639AC). That of an animated action comes from its clip as it attaches, so a new object has none
    /// yet, and one that is used `again` has kept it (100-p57-k, seq 93622 and 626930).
    pub fn time_groups(&mut self, again: bool) {
        for i in 0..self.abilities.len() {
            if let Attack::Group(group) = &self.abilities[i].attack {
                let children = group.children.iter().map(|child| &self.abilities[child.0]);
                let known = children.filter(|a| again || matches!(a.attack, Attack::Buffs { .. }));
                let periods = known.map(|a| a.cooldown.period);
                let period = match group.kind {
                    Grouping::Sequence { .. } => periods.fold(Fp::from(0), |sum, own| sum + own),
                    Grouping::Parallel => periods.fold(Fp::from(0), Fp::max),
                };
                self.abilities[i].cooldown.period = period;
            }
        }
    }
    /// FaceSwitcher.StartSwitch 26A6150. `to` is the parsed direction, which with the face before it
    /// decides the way round (2BFF368). The first direction and a forced one show at once.
    fn switch(
        &mut self,
        (left, back): (bool, bool),
        to: u8,
        forced: bool,
        tweens: &mut UnitTweens,
    ) {
        let old = (self.left, self.back);
        (self.left, self.back) = (left, back);
        if forced || self.unturned {
            self.unturned = false;
            self.stop_turn(tweens);
        } else if old != (left, back) {
            // It completes the turn before (26A87A4). In its first half that shows the new side at
            // once, since the completed one takes the side of the moment (26A8FC0, 26A92AC).
            let first_half = self.turn.is_some_and(|(turn, _)| turn.from.is_some());
            self.stop_turn(tweens);
            // Without a body nothing shows it.
            self.turn = self.body.map(|body| {
                let turn = Turn {
                    from: Some(if first_half { (left, back) } else { old }),
                    clockwise: match to {
                        1 => old.1,
                        3 => !old.1,
                        _ => true,
                    },
                    part: 0.,
                };
                (turn, tweens.start_half_turn(body.half_turn))
            });
        }
    }
    /// Shows the side it was last told to face, without a turn.
    pub fn stop_turn(&mut self, tweens: &mut UnitTweens) {
        if let Some((_, tween)) = self.turn.take() {
            tweens.stop_turn(tween);
        }
    }
    /// A step of the running half (26A8EE4, 26A91A8).
    pub fn show_turn(&mut self, part: f32) {
        if let Some((turn, _)) = &mut self.turn {
            turn.part = part;
        }
    }
    /// The first half shows the new side and starts the second (26A8FC0), after which the graphic is
    /// at rest (26A9284).
    pub fn end_half_turn(&mut self, tweens: &mut UnitTweens) {
        let first = self.turn.take().filter(|(turn, _)| turn.from.is_some());
        self.turn = first.zip(self.body).map(|((turn, _), body)| {
            let turn = Turn {
                from: None,
                part: 0.,
                ..turn
            };
            (turn, tweens.start_half_turn(body.half_turn))
        });
    }
    /// What its animator shows of it.
    pub fn pose(&self) -> Pose {
        let turn = self.turn.map(|(turn, _)| turn);
        let shown = turn.and_then(|turn| turn.from);
        let (left, back) = shown.unwrap_or((self.left, self.back));
        Pose { left, back, turn }
    }
    /// SingleSpineAnimator.OnFaceChanged (26B4C28, 26F2E00) compares the direction as given. Every
    /// caller passes a unit vector or one longer than 0.2, so a mostly horizontal one always turns.
    pub fn face(&mut self, to: Vec2, forced: bool, tweens: &mut UnitTweens) {
        self.face_to = to;
        if to.0.abs() > 0.05 {
            let left = to.0 < 0.;
            self.switch((left, false), if left { 3 } else { 1 }, forced, tweens);
        }
    }
    /// The entry `mode`, if the unit has it and is in another one. SwitchMode does nothing for any
    /// other index (2BC7A1C-30) and for the current mode, whichever index names it (2BC7750-70).
    pub fn other_mode(&self, mode: usize) -> Option<&ModeEntry> {
        let next = self.modes.get(mode)?;
        (next.path_id != self.modes[self.mode].path_id).then_some(next)
    }
    /// Unit.get_currentModeIndex 2BC38C0: a mode keeps the first index that names it
    /// (UnitMode.InitOnce 2BD0F58).
    pub fn mode_index(&self) -> usize {
        let current = self.modes[self.mode].path_id;
        let mut modes = self.modes.iter();
        let first = modes.position(|mode| mode.path_id == current);
        first.expect("the current mode is one of them")
    }
    /// The slots of the current mode.
    pub fn slots(&self) -> Mode {
        *self.modes[self.mode]
            .slots
            .as_ref()
            .expect("only an executable mode becomes current")
    }
    /// Every ability that counts down: that of the skill and the common ones, then the attacks.
    pub fn attached(&self) -> impl Iterator<Item = AbilityId> + use<> {
        let commons = self.commons.clone();
        self.strike.into_iter().chain(commons).chain(self.attacks())
    }
    /// The abilities of the current mode and the one that stands in for its attack.
    pub fn attacks(&self) -> impl Iterator<Item = AbilityId> + use<> {
        let replacement = self.replacement.map(|by| by.ability);
        self.slots().abilities().chain(replacement)
    }
    /// Unit.TryFindFirstAttachedAbility: loading gives a name to one ability only.
    pub fn named(&self, name: &str) -> Option<AbilityId> {
        let named = |ability: &Ability| ability.name.as_deref() == Some(name);
        self.abilities.iter().position(named).map(AbilityId)
    }
    /// Ability.get_isAffecting. A parallel group with `_alsoCheckChildrenAffecting` has an effect as long
    /// as any child does (306303C).
    pub fn affects(&self, ability: AbilityId) -> bool {
        let ability = &self.abilities[ability.0];
        let child = match &ability.attack {
            Attack::Group(AbilityGroup {
                children,
                kind: Grouping::Parallel,
                ..
            }) => children.iter().any(|&child| self.affects(child)),
            _ => false,
        };
        child || ability.affects()
    }
    /// Ability.get_isReady 2688E94 of an attached ability: it is cooled down and has no effect.
    pub fn ready(&self, ability: AbilityId) -> bool {
        self.abilities[ability.0].cooldown.ready() && !self.affects(ability)
    }
    /// Character.attack and attackTrigger 2B5B4F4: those of the replacement, if there is one. Without
    /// a trigger of its own it takes the target of the other.
    pub fn attack(&self) -> Option<(AbilityId, TriggerId)> {
        let (ability, trigger) = self.slots().attack?;
        Some(match self.replacement {
            Some(by) => (by.ability, by.trigger.unwrap_or(trigger)),
            None => (ability, trigger),
        })
    }
    /// Character.RegisterReplacement 2B67044 and Ability.UpdateCooldownToMatch 268AA1C: `by` takes
    /// over what is left of the cooldown.
    pub fn replace_attack(&mut self, by: Replacement) {
        let (current, _) = self.attack().expect("every mode of an operator attacks");
        let left = self.abilities[current.0].cooldown.remaining;
        let attack_time = self.attack_time();
        let ability = &mut self.abilities[by.ability.0];
        ability.attach(attack_time);
        ability.cooldown.remaining = left;
        self.replacement = Some(by);
    }
    /// Character.ClearReplacement 2B671B0: the attack of the mode takes the cooldown back.
    pub fn restore_attack(&mut self) {
        let by = self
            .replacement
            .take()
            .expect("only a replaced attack is restored");
        let left = self.abilities[by.ability.0].cooldown.remaining;
        let (own, _) = self.attack().expect("every mode of an operator attacks");
        self.abilities[own.0].cooldown.remaining = left;
    }
    /// ActivateMode 2BCBB8C attaches the abilities of the next mode, none of which is casting.
    /// Each timer is at zero then, whatever was left. The triggers are not reset.
    pub fn attach(&mut self, mode: usize) {
        self.mode = mode;
        let attack_time = self.attack_time();
        for ability in self.slots().abilities() {
            self.abilities[ability.0].attach(attack_time);
        }
    }
    /// The attack, if its ability is ready, with its trigger if that searches now. It does not
    /// while it is not due (2B47110-18), nor for a unit that cannot attack, which leaves it alone
    /// (2B67A04, 2B9DF58).
    pub fn poll_attack(&mut self, frame: u32) -> Option<(AbilityId, Option<TriggerId>)> {
        let (ability, trigger) = self.attack()?;
        if !self.ready(ability) {
            return None;
        }
        let searches = self.can_attack() && self.triggers[trigger.0].ticker.due(frame);
        Some((ability, searches.then_some(trigger)))
    }
    /// Entity.baseForceLevel 27B4A7C.
    pub(crate) fn force_level(&self) -> i32 {
        self.int(Attribute::BaseForceLevel)
    }
    /// Enemy.massLevel 2B7A954.
    pub(crate) fn mass_level(&self) -> i32 {
        self.int(Attribute::MassLevel)
    }
    /// Entity.tauntLevel 27B49F0.
    pub fn taunt(&self) -> i32 {
        self.int(Attribute::TauntLevel)
    }
}

#[derive(Clone)]
pub(crate) struct Character {
    pub unit: Unit,
    pub card: usize,
    /// The time it was built (Character +3B8).
    pub built_at: Fp,
    /// Its hatred without taunt, as of when it was built or its taunt level last changed.
    pub built_hatred: Fp,
    pub tile: crate::stage::GridPosition,
    pub direction: u8,
    pub born_remaining: Fp,
    /// Until when it stays in ATTACK without a target (AttackState +18): `_escapeTime` after the
    /// end of its last cast.
    pub escape: Fp,
    pub blocked: Vec<InstanceId>,
    /// The buffs that the talents below its current mode have put on it and then on others, and those
    /// of its global aura, each with the index of its talent (Ability +78, AuraAbility +180,
    /// GlobalAuraAbility +178) and the unit that has it. One that is gone with its unit stays listed,
    /// as natively, and is left alone. A unit that did not take the buff, or that an aura has met while it
    /// was `AllyTargetFree`, is listed without one.
    pub granted: Vec<(usize, ObjectPtr, Option<BuffId>)>,
    /// How its global auras listen to the pool of the battle.
    pub listeners: Vec<(BattleEvent, Listener)>,
    /// The buffs that the ToggleablePassiveBuffAbility of its trait has put on it, while that is on.
    pub toggled: Option<Vec<BuffId>>,
    pub search: PeriodicTicker,
    /// The side it blocks (blockSideMask 2B5C934), whichever it attacks. `None` on a tile where it
    /// blocks no one.
    pub blocks: Option<BattleSide>,
    pub height: f32,
    pub action: Action,
    /// Whether its state machine has stopped (StateMachine.isRunning 462C088): it leaves, and is no longer
    /// alive whatever its HP.
    pub stopped: bool,
    /// `None` for a member without one.
    pub skill: Option<Skill>,
}
/// Character.States.State once deployed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Idle = 1,
    Attack = 2,
    Skill = 4,
    Stun = 5,
}

/// MapUtil.ParseDirection (2BFEB54): 0 up, 1 right, 2 down or 3 left, the first of the nearest.
/// `sideways` favours right and left.
fn parse_direction(to: Vec2, sideways: f32) -> u8 {
    let (x, y) = norm(to);
    let mut nearest = (y, 0);
    for (dot, direction) in [(sideways + x, 1), (-y, 2), (sideways - x, 3)] {
        if dot > nearest.0 {
            nearest = (dot, direction);
        }
    }
    nearest.1
}

impl Character {
    pub(crate) const ATTACK: i32 = Action::Attack as i32;
    pub(crate) const SKILL: i32 = Action::Skill as i32;
    pub(crate) const STUN: i32 = Action::Stun as i32;
    pub(crate) const DEAD: i32 = 6;
    pub(crate) const BORN: i32 = 7;

    /// Character.UpdateHatred 2B65E74, constants 2B6FD9C-CC: a later one has more, and each taunt
    /// level outweighs that. `count` is how many have been built in this frame so far.
    pub fn built_hatred(count: i32, time: Fp) -> Fp {
        (Fp::from(count) + time * Fp::from(1000)).clamp(Fp::from(0), Self::TAUNT_GAP)
    }
    const TAUNT_GAP: Fp = Fp::from_float(3e8);
    pub fn hatred(&self) -> Fp {
        self.built_hatred + Fp::from(self.unit.taunt()) * Self::TAUNT_GAP
    }

    /// The state poll. BORN ends in STUN when the flag is set (2B71154); clearing leads to IDLE. So
    /// does the flag in SKILL (2B743B0, 2B74538), and the next poll goes on to STUN. ATTACK leads there
    /// without it, if the operator cannot attack any more (2B738C8).
    pub fn tick(&mut self, dt: Fp, tweens: &mut UnitTweens) -> Option<(i32, i32)> {
        let from = self.state();
        if !self.located() {
            self.born_remaining = self.born_remaining - dt;
        }
        match (self.unit.stunned(), self.action) {
            (true, Action::Skill) | (false, Action::Stun) => self.idle(tweens),
            (true, _) => self.action = Action::Stun,
            (false, Action::Attack) if !self.unit.can_attack() => self.idle(tweens),
            (false, _) => {}
        }
        let to = self.state();
        (from != to).then_some((from, to))
    }
    /// The state change after a target search at `now` found `attacking` (2B73AF0).
    pub fn engage(
        &mut self,
        attacking: bool,
        now: Fp,
        tweens: &mut UnitTweens,
    ) -> Option<(i32, i32)> {
        let from = self.state();
        if attacking {
            self.action = Action::Attack;
        } else if self.action != Action::Idle && now >= self.escape {
            self.idle(tweens);
        }
        let to = self.state();
        (from != to).then_some((from, to))
    }
    /// Whether the state is IDLE or ATTACK, which choose attacks.
    pub fn acts(&self) -> bool {
        self.located() && matches!(self.action, Action::Idle | Action::Attack)
    }
    /// SwitchToSkillState 2B603C4. From BORN it locates the operator, as any exit of BORN does
    /// (2B71248).
    pub fn enter_skill(&mut self) -> (i32, i32) {
        let from = self.state();
        self.born_remaining = self.born_remaining.min(Fp::from(0));
        self.action = Action::Skill;
        (from, Self::SKILL)
    }
    /// The end of the cast that SKILL waits for (2B74A28).
    pub fn leave_skill(&mut self, tweens: &mut UnitTweens) -> (i32, i32) {
        self.idle(tweens);
        (Self::SKILL, self.state())
    }
    /// The current state starts again, as if it had just been entered. BORN then takes `born` again.
    pub fn restart(&mut self, born: Fp, tweens: &mut UnitTweens) {
        match self.state() {
            Self::BORN => self.born_remaining = born,
            Self::ATTACK => self.escape = Fp::from(0),
            Self::STUN | Self::SKILL => {}
            _ => self.idle(tweens),
        }
    }
    /// IDLE turns to the deployment direction unless it blocks (2B71340, 2B67C44).
    fn idle(&mut self, tweens: &mut UnitTweens) {
        self.action = Action::Idle;
        if self.blocked.is_empty() {
            self.look(self.deployment(), false, true, tweens);
        }
    }
    /// The turn of Character.OnBorn (2B698D0-2B699F0): up and down lean to the side of `starts`.
    /// Without one the graphic stays on the side it was made with.
    pub fn face_born(&mut self, starts: Option<Ordering>, tweens: &mut UnitTweens) {
        let (x, y) = self.deployment();
        let to = match starts {
            Some(side) if x == 0. => norm((f32::from(side as i8) * 0.5, y)),
            _ => (x, y),
        };
        self.face(to, true, tweens);
    }
    /// Entity.FaceToDirection 27B6238 without `force` and `idle`.
    pub fn face_deployment(&mut self, tweens: &mut UnitTweens) {
        self.face(self.deployment(), false, tweens);
    }
    fn deployment(&self) -> Vec2 {
        [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)][usize::from(self.direction)]
    }
    /// The turn to what a cast looks at, or a `forced` one, which shows at once.
    pub fn face(&mut self, to: Vec2, forced: bool, tweens: &mut UnitTweens) {
        self.look(to, forced, false, tweens);
    }
    /// CharacterAnimator.OnFaceChanged (26A5E8C, 26A60F0). A cast that looks sideways keeps the
    /// front or back (26A84B4); an idle or forced turn has the back only for up (26A8564-74,
    /// 26A6188-98).
    fn look(&mut self, to: Vec2, forced: bool, idle: bool, tweens: &mut UnitTweens) {
        self.unit.face_to = to;
        let left = match parse_direction(to, 0.) {
            1 => false,
            3 => true,
            // MathUtil.LT and GT of floats (99EA7B8, 99EA740).
            _ if to.0.abs() > 0.2 + EPS => to.0 < 0.,
            _ => self.unit.left,
        };
        let direction = parse_direction(to, 0.25);
        let back = match direction {
            0 => true,
            1 | 3 if !(forced || idle) => self.unit.back,
            _ => false,
        };
        self.unit.switch((left, back), direction, forced, tweens);
    }

    /// PlayAnimationInternal 26A62DC-63F4 for an animation that the back does not have, if that
    /// shows (26A62F4-FC).
    pub fn show_front(&mut self, tweens: &mut UnitTweens) {
        if self.unit.pose().back {
            self.face_front(tweens);
        }
    }
    /// The forced Entity.FaceToFront 27B64AC, which leans to the side it faces (26A4C0C).
    pub fn face_front(&mut self, tweens: &mut UnitTweens) {
        let side = if self.unit.left { -0.5 } else { 0.5 };
        self.face((side, -1.), true, tweens);
    }

    /// Set for good when the BORN state ends (2B70F14).
    pub fn located(&self) -> bool {
        self.born_remaining <= Fp::from(0)
    }
    pub fn state(&self) -> i32 {
        if !self.located() {
            Self::BORN
        } else {
            self.action as i32
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A unit with these attributes.
    fn unit(own: &[(Attribute, i32)]) -> Unit {
        let mut panel = Panel([0; Panel::LEN]);
        panel.set(Attribute::MaxHp, Fp::from(1));
        for &(attribute, value) in own {
            panel.set(attribute, Fp::from(value));
        }
        Unit::new(panel, PlayerSide::Default, BattleSide::Enemy, None)
    }
    /// What an attack of `atk` comes to, times 42949672 for the types with a percentage.
    #[test]
    fn each_damage_type_has_its_formula() {
        use Attribute::*;
        use DamageType::*;
        let foe = unit(&[(Def, 80), (Res, 80), (EpDamageResistance, 15)]);
        let by = unit(&[(DefPenetrateFixed, 20), (ResPenetrateFixed, 20)]);
        let mut sharp = by.clone();
        sharp.overwrite(DefPenetrate, Fp::from_float(0.25));
        sharp.overwrite(ResPenetrate, Fp::from_float(0.25));
        let info = |damage| AttackInfo::new(Fp::from(190), damage, Fp::from(1));
        let percent = |rest: i64| Fp::from_raw(190 * rest * 42_949_672);
        // The fixed part goes first (2735190-27351F0).
        for (damage, by, expected) in [
            (Physical, None, Fp::from(110)),
            (Physical, Some(&by), Fp::from(130)),
            (Physical, Some(&sharp), Fp::from(145)),
            (Arts, None, percent(20)),
            (Arts, Some(&sharp), percent(55)),
            (Element, Some(&sharp), percent(85)),
            (Pure, Some(&sharp), Fp::from(190)),
            (Heal, Some(&sharp), Fp::from(190)),
        ] {
            assert_eq!(foe.calculate(&info(damage), by), expected, "{damage:?}");
        }
        // More than there is heals nobody.
        let bare = unit(&[(Def, 10), (Res, 10)]);
        assert_eq!(bare.calculate(&info(Physical), Some(&by)), Fp::from(190));
        assert_eq!(bare.calculate(&info(Arts), Some(&by)), percent(100));
    }
    /// 100-p57-t battle 0, #16384 and #16501, and prep M2: 5 percent at least, of the types that something
    /// reduces.
    #[test]
    fn a_hit_does_a_twentieth_at_least() {
        let raw = |atk: i32, damage, own: &[(Attribute, i32)]| {
            let info = AttackInfo::new(Fp::from(atk), damage, Fp::from(1));
            unit(own).calculate(&info, None).raw_value()
        };
        use Attribute::{Def, Res};
        use DamageType::{Arts, Physical};
        assert_eq!(raw(251, Physical, &[]), 1_078_036_791_296);
        assert_eq!(raw(190, Physical, &[(Def, 347)]), 40_802_189_920);
        assert_eq!(raw(130, Physical, &[(Def, 227)]), 27_917_287_840);
        assert_eq!(raw(190, Arts, &[(Res, 20)]), 652_835_014_400);
        assert_eq!(raw(190, Arts, &[(Res, 100)]), 40_802_189_920);
        assert_eq!(raw(500, Arts, &[(Res, 30)]), 1_503_238_520_000);
    }
    /// GetFinalAtk 27354B4: the addition counts from a scale above the tolerance on, and nothing goes below
    /// zero.
    #[test]
    fn an_addition_needs_a_scale() {
        for (scale, addition, expected) in [(42_949, 7, 0), (42_950, 7, 0), (42_951, 7, 7)] {
            let info = AttackInfo {
                addition: Fp::from(addition),
                ..AttackInfo::new(Fp::from(0), DamageType::Pure, Fp::from_raw(scale))
            };
            assert_eq!(info.final_atk(), Fp::from(expected), "{scale}");
        }
        let info = AttackInfo::new(Fp::from(-5), DamageType::Pure, Fp::from(1));
        assert_eq!(info.final_atk(), Fp::from(0));
    }
}

use super::ability::{
    Ability, AbilityData, AbilityId, DamageType, Mode, Playing, Selector, Trigger, TriggerId,
};
use super::buff::{Active, Buff, Flag, Modifying, effective};
use crate::engine::{Fp, InstanceId, PlayerSide, Timer};
use crate::math::{EPS, Vec2, norm};
use crate::stage::LoadError;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel(pub [i64; Panel::LEN]);

impl Panel {
    pub const LEN: usize = 38;
    pub(crate) const HP: usize = 0;
    pub(crate) const ATK: usize = 1;
    pub(crate) const DEF: usize = 2;
    pub(crate) const RES: usize = 3;
    pub(crate) const COST: usize = 4;
    pub(crate) const BLOCK: usize = 5;
    pub(crate) const MOVE_SPEED: usize = 6;
    pub(crate) const ATTACK_SPEED: usize = 7;
    pub(crate) const BASE_ATTACK_TIME: usize = 8;
    pub(crate) const HP_RECOVERY_PER_SEC: usize = 13;
    pub(crate) const SP_RECOVERY_PER_SEC: usize = 14;
    pub(crate) const MAX_DEPLOY_COUNT: usize = 16;
    pub(crate) const HP_RECOVERY_PER_SEC_BY_MAX_HP_RATIO: usize = 19;
    pub(crate) const TAUNT: usize = 20;
    pub(crate) const RESPAWN: usize = 21;

    pub(crate) const MASS_LEVEL: usize = 23;
    pub(crate) const BASE_FORCE_LEVEL: usize = 24;
    pub(crate) const ONE_MINUS_STATUS_RESISTANCE: usize = 26;
    pub(crate) const MAX_EP: usize = 28;
    pub(crate) const SP_RECOVER_RATIO: usize = 30;
    pub(crate) const EP_DAMAGE_RESISTANCE: usize = 31;
    pub(crate) const EP_RESISTANCE: usize = 32;
    pub(crate) const DAMAGE_HITRATE_PHYSICAL: usize = 33;
    pub(crate) const DAMAGE_HITRATE_MAGICAL: usize = 34;
    pub(crate) const EP_BREAK_RECOVER_SPEED: usize = 35;
    pub(crate) const SLOW_DOWN: usize = 36;
    pub(crate) const BLOCK_RADIUS_SCALE: usize = 37;

    /// The range that native keeps the attribute of a slot in: the AttributeMeta of its field
    /// (cs 219547-219640), applied to raw values (26FC51C) and to modified ones (26FFE48). A slot
    /// without a constant above is always 0.
    pub(crate) fn clamp(slot: usize, value: Fp) -> Fp {
        let (min, max) = match slot {
            Self::HP => (Fp::from(1), None),
            Self::MOVE_SPEED => (Fp::from_float(0.1), None),
            Self::ATTACK_SPEED => (Fp::from(20), None),
            Self::TAUNT => (Fp::from(-2), Some(2)),
            Self::RES | Self::EP_DAMAGE_RESISTANCE | Self::EP_RESISTANCE => {
                (Fp::from(0), Some(100))
            }
            Self::HP_RECOVERY_PER_SEC_BY_MAX_HP_RATIO
            | Self::DAMAGE_HITRATE_PHYSICAL
            | Self::DAMAGE_HITRATE_MAGICAL
            | Self::SLOW_DOWN => (Fp::from(0), Some(1)),
            Self::ONE_MINUS_STATUS_RESISTANCE => (Fp::from_float(0.001), Some(1000)),
            Self::MAX_EP => (Fp::from(0), Some(1000)),
            Self::MASS_LEVEL | Self::BASE_FORCE_LEVEL => return value,
            _ => (Fp::from(0), None),
        };
        let value = value.max(min);
        max.map_or(value, |max| value.min(Fp::from(max)))
    }
    /// How long a point of HP takes. Without a positive rate no timer accepts it (27BCFC0-D028).
    fn recovery_period(&self) -> Fp {
        let slot = |slot: usize| Fp::from_raw(self.0[slot]);
        // Entity.sumUpHpRecoveryPerSec 27B0EA0.
        let share = slot(Self::HP) * slot(Self::HP_RECOVERY_PER_SEC_BY_MAX_HP_RATIO);
        let rate = slot(Self::HP_RECOVERY_PER_SEC) + share;
        if rate.above(Fp::from(0)) {
            Fp::from(1) / rate
        } else {
            Fp::from(-1)
        }
    }
    pub(crate) fn block(self) -> i32 {
        Fp::from_raw(self.0[Self::BLOCK]).as_int()
    }
    pub(crate) fn cost(&self) -> i32 {
        Fp::from_raw(self.0[Self::COST]).as_int()
    }
    pub(crate) fn respawn(&self) -> Fp {
        Fp::from_raw(self.0[Self::RESPAWN])
    }
}

/// What a unit needs to be found and hit.
#[derive(Clone, Copy)]
pub(crate) struct Body {
    pub radius: f32,
    pub hit: [f32; 3],
}
/// What the prefab configures for combat.
#[derive(Clone)]
pub(crate) struct Combat {
    pub body: Body,
    /// One per distinct path ID over all modes, which refer to them by index.
    pub abilities: Vec<AbilityData>,
    pub triggers: Vec<Selector>,
    pub modes: Vec<ModeEntry>,
    /// The side its graphic faces until it is turned.
    pub left: bool,
}
/// One entry of `_modes`.
#[derive(Clone)]
pub(crate) struct ModeEntry {
    /// Entries with the same one are the same mode.
    pub path_id: i64,
    /// Why a run cannot execute the mode, which is never the case for the first entry.
    pub slots: Result<Mode, Refusal>,
}
/// Why a run cannot execute a mode.
#[derive(Clone, Debug)]
pub(crate) struct Refusal(pub Arc<LoadError>);
/// It is plain text about the export, without the foreign cause that a [LoadError::Syntax] carries,
/// and nothing changes it, so a panic cannot leave it half-changed.
impl std::panic::UnwindSafe for Refusal {}
impl std::panic::RefUnwindSafe for Refusal {}

/// Modifier.CancelReason, of the hits that can be cancelled here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cancel {
    /// NONE: a heal on a heal-free unit gets no other (27C192C), nor does an amount of zero, which
    /// counts as cancelled from the start (29CEF28-78).
    None = 0,
    Unhurtable = 1,
}
/// What a hit did to its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settled {
    /// The amount by the formula, whatever became of it.
    pub calculated: Fp,
    /// How much of it changed the HP: positive for a heal.
    pub change: Fp,
    pub cancelled: Option<Cancel>,
}

/// BObject.sideType: one side, never a selector or block mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BattleSide {
    Ally,
    Enemy,
    Neutral,
}
#[derive(Clone)]
pub(crate) struct Unit {
    /// The panel it was made with.
    base: Panel,
    /// `base` as its buffs modify it.
    pub panel: Panel,
    pub hp: Fp,
    /// Entity.m_hpRecoverTimer: a point of HP each time.
    recovery: Timer,
    pub player_side: PlayerSide,
    pub side: BattleSide,
    /// `None` without a squad.
    pub body: Option<Body>,
    pub abilities: Vec<Ability>,
    pub triggers: Vec<Trigger>,
    /// Without a squad, only an empty mode 0.
    pub modes: Vec<ModeEntry>,
    /// Index of the current mode, the only one whose abilities are attached.
    pub mode: usize,
    /// In order of addition, which is that of their UIDs.
    buffs: Vec<Active>,
    /// By slot.
    modifying: BTreeMap<usize, Modifying>,
    /// `stunImmune` of its data.
    pub stun_immune: bool,
    pub playing: Option<Playing>,
    pub left: bool,
    pub back: bool,
}

/// The slots that `buff` modifies, each once and in ascending order.
fn slots(buff: &Buff) -> Vec<usize> {
    let slots = buff.modifiers.iter().map(|m| m.attribute.slot());
    let mut slots: Vec<_> = slots.collect();
    slots.sort_unstable();
    slots.dedup();
    slots
}

impl Unit {
    pub(crate) const FINISHED: i32 = -1;

    pub fn max_hp(&self) -> Fp {
        Fp::from_raw(self.panel.0[Panel::HP])
    }
    pub fn atk(&self) -> Fp {
        Fp::from_raw(self.panel.0[Panel::ATK])
    }
    /// How a hit changes the HP by the formula.
    fn calculate(&self, atk: Fp, damage: DamageType) -> Fp {
        let floor = atk * Fp::from_float(0.05);
        match damage {
            DamageType::Physical => -(atk - Fp::from_raw(self.panel.0[Panel::DEF])).max(floor),
            DamageType::Arts => {
                let rest = Fp::from(100) - Fp::from_raw(self.panel.0[Panel::RES]);
                -(atk * rest * Fp::from_float(0.01)).max(floor)
            }
            // Nothing of the target reduces it (27350CC).
            DamageType::Heal => atk,
        }
    }
    /// Whether the amount of a hit is more than MathUtil.IsZero accepts. ApplyModifier returns
    /// before it asks the target for anything less (27AA040).
    pub fn is_hit(&self, atk: Fp, damage: DamageType) -> bool {
        !self.calculate(atk, damage).near(Fp::from(0))
    }
    /// Entity.ApplyModifier 27A9F3C, for a unit that is alive.
    pub fn settle(&mut self, atk: Fp, damage: DamageType) -> Settled {
        let change = self.calculate(atk, damage);
        // OnTakeHeal 27C1908-34, OnTakeDamage 27C4670-94.
        let cancelled = match damage {
            _ if !self.is_hit(atk, damage) => Some(Cancel::None),
            DamageType::Heal => self.has(Flag::HealFree).then_some(Cancel::None),
            DamageType::Physical | DamageType::Arts => {
                self.has(Flag::Invincible).then_some(Cancel::Unhurtable)
            }
        };
        let before = self.hp;
        if cancelled.is_none() {
            self.set_hp(before + change);
        }
        Settled {
            calculated: change.max(-change),
            change: self.hp - before,
            cancelled,
        }
    }
    /// The part of Entity.alive that asks for HP (27AEF5C). It is more than what kills: exactly the
    /// tolerance is neither dead nor alive.
    pub fn has_hp(&self) -> bool {
        self.hp.above(Fp::from(0))
    }
    /// SetHpInternal 27BD9D8, 27BDA70. A unit that is not alive takes none (27BD47C-8C).
    fn set_hp(&mut self, hp: Fp) {
        if !self.has_hp() {
            return;
        }
        self.hp = hp.min(self.max_hp());
        if self.hp.at_most(Fp::from(0)) {
            self.hp = Fp::from(0);
        }
    }
    /// Entity._UpdateHpRecovery 27BF374. At full HP the points are lost.
    pub fn recover(&mut self, dt: Fp) {
        self.recovery.update(dt);
        while self.recovery.next() {
            self.set_hp(self.hp + Fp::from(1));
        }
    }
    /// Those that have not ended.
    pub fn buffs(&self) -> impl Iterator<Item = &Buff> {
        let active = self.buffs.iter().filter(|active| !active.ended);
        active.map(|active| &active.buff)
    }
    /// The UID of the one that has not ended and that `is` accepts.
    pub fn find_buff(&self, is: impl Fn(u32, &Buff) -> bool) -> Option<u32> {
        let mut buffs = self.buffs.iter();
        let found = buffs.find(|b| !b.ended && is(b.uid, &b.buff));
        found.map(|active| active.uid)
    }
    /// The UIDs of the list as it is now, which later changes of it leave alone.
    pub fn buff_uids(&self) -> Vec<u32> {
        self.buffs.iter().map(|active| active.uid).collect()
    }
    pub fn add_buff(&mut self, uid: u32, buff: Buff) {
        let slots = slots(&buff);
        for &slot in &slots {
            self.modifying.entry(slot).or_default().add(uid);
        }
        self.buffs.push(Active {
            uid,
            buff,
            ended: false,
        });
        self.retouch(slots);
    }
    /// Buff.OnDisable 2744318, called by MarkFinish.
    pub fn end_buff(&mut self, uid: u32) {
        let mut buffs = self.buffs.iter();
        let active = buffs.find(|active| active.uid == uid);
        let buff = &active.expect("only a buff of the unit ends").buff;
        let (slots, flags) = (slots(buff), !buff.flags.is_empty());
        for slot in &slots {
            let modifying = self.modifying.get_mut(slot);
            modifying.expect("a modified slot has its set").remove(uid);
        }
        self.retouch(slots);
        // RemoveModifier reports its flags last (26FF17C), which finishes the buffs that have ended
        // (276CFB8). This one counts as ended only afterwards (2741AAC).
        if flags {
            self.finish_buffs();
        }
        let ended = self.buffs.iter_mut().find(|active| active.uid == uid);
        ended.expect("only ended buffs finish").ended = true;
    }
    /// BuffContainer._CheckFinishedBuffs 274D7E4, from the last buff to the first (8C9C8FC). The
    /// OnFinish of each, 2744500, calls RemoveModifier again (27445D8), which finds nothing in the
    /// sets and updates the attributes all the same (26FF118-58).
    ///
    /// It cannot kill: whatever else changes the HP comes after a finish, so the ratio of the
    /// maximum finds the HP that it has left itself, and takes 1 raw at most.
    pub fn finish_buffs(&mut self) {
        while let Some(index) = self.buffs.iter().rposition(|active| active.ended) {
            let Active { buff, .. } = self.buffs.remove(index);
            self.retouch(slots(&buff));
        }
    }
    /// Forgets the buffs that wait for their finish, for a unit that dies or leaves: nothing reads
    /// what that would still update.
    pub fn drop_ended_buffs(&mut self) {
        self.buffs.retain(|active| !active.ended);
    }
    /// The UIDs of the buffs that end here, for a unit whose state machine has stopped. Its HP stays
    /// (27BD378), and nothing reads its timers any more, which native updates twice for each buff.
    pub fn clear_buffs(&mut self) -> Vec<u32> {
        self.panel = self.base;
        self.modifying.clear();
        self.buffs.drain(..).map(|active| active.uid).collect()
    }
    /// Buff.OnTick 2744640: whether the lifetime of this one is over now. One that has ended, or is
    /// gone, does nothing.
    pub fn tick_buff(&mut self, uid: u32, dt: Fp) -> bool {
        let mut buffs = self.buffs.iter_mut();
        let Some(active) = buffs.find(|active| active.uid == uid && !active.ended) else {
            return false;
        };
        let lifetime = &mut active.buff.lifetime;
        *lifetime = lifetime.map(|left| left - dt);
        lifetime.is_some_and(|left| left <= Fp::from(0))
    }
    /// Attributes.GetAbnormalFlag 2700480: an immunity hides the flag, and its buff stays.
    pub fn has(&self, flag: Flag) -> bool {
        let immune = flag == Flag::Stunned && self.stun_immune;
        !immune && self.buffs().any(|buff| buff.flags.contains(&flag))
    }
    /// Entity.isStunned 27B1394.
    pub fn stunned(&self) -> bool {
        self.has(Flag::Stunned)
    }
    /// Whether it holds no enemy: Character.OnTick 2B68DA4-B8, SearchBlockee 2BB1640-64.
    pub fn blocks_none(&self) -> bool {
        self.has(Flag::BlockFree) || self.stunned()
    }
    /// Updates `slots`, in ascending order, once their sets are complete. Attributes.AddModifier
    /// 26FD770-A0 and RemoveModifier 26FF128-58 mark one slot and call Entity.OnAttributeDirty
    /// 27C383C before they mark the next, so a callback sees the old value of every later slot. It
    /// comes even for one that keeps its value.
    fn retouch(&mut self, slots: Vec<usize>) {
        let max = self.max_hp();
        for slot in slots {
            self.panel.0[slot] = self.effective(slot).raw_value();
            match slot {
                Panel::HP => {
                    self.set_hp(self.hp / max * self.max_hp());
                    self.retime_recovery();
                }
                Panel::HP_RECOVERY_PER_SEC | Panel::HP_RECOVERY_PER_SEC_BY_MAX_HP_RATIO => {
                    self.retime_recovery();
                }
                Panel::ATTACK_SPEED | Panel::BASE_ATTACK_TIME => {
                    for ability in self.slots().abilities() {
                        self.abilities[ability.0].retime(self.panel);
                    }
                }
                // Read where they are used.
                _ => {}
            }
        }
    }
    fn effective(&self, slot: usize) -> Fp {
        let uids = self.modifying.get(&slot).into_iter();
        let uids = uids.flat_map(Modifying::uids);
        let buffs = uids.map(|uid| {
            let mut buffs = self.buffs.iter();
            let active = buffs.find(|active| active.uid == uid);
            &active.expect("a set names buffs of its unit").buff
        });
        effective(self.base, slot, buffs)
    }
    /// 27C3B7C-C38: what is due at the old rate comes first.
    fn retime_recovery(&mut self) {
        self.recover(Fp::from(0));
        self.recovery.retime(self.panel.recovery_period());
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
        let (body, abilities, triggers, modes, left) = match combat {
            Some(c) => (Some(c.body), c.abilities, c.triggers, c.modes, c.left),
            None => {
                let empty = ModeEntry {
                    path_id: 0,
                    slots: Ok(Mode::default()),
                };
                (None, vec![], vec![], vec![empty], false)
            }
        };
        let abilities = abilities.into_iter();
        let trigger = |selector| Trigger {
            selector,
            next_search: 0,
        };
        Self {
            hp: Fp::from_raw(panel.0[Panel::HP]),
            recovery: Timer::new(panel.recovery_period()),
            base: panel,
            panel,
            player_side,
            side,
            body,
            abilities: abilities.map(|a| Ability::new(a, panel)).collect(),
            triggers: triggers.into_iter().map(trigger).collect(),
            modes,
            mode: 0,
            buffs: Vec::new(),
            modifying: BTreeMap::new(),
            stun_immune: false,
            playing: None,
            left,
            back: false,
        }
    }
    /// SingleSpineAnimator.OnFaceChanged (26B4C28, 26F2E00) compares the direction as given. Every
    /// caller passes a unit vector or one longer than 0.2, so a mostly horizontal one always turns.
    pub fn face(&mut self, (x, _): Vec2) {
        if x.abs() > 0.05 {
            self.left = x < 0.;
        }
    }
    /// The slots of the current mode.
    pub fn slots(&self) -> Mode {
        *self.modes[self.mode]
            .slots
            .as_ref()
            .expect("only an executable mode becomes current")
    }
    /// ActivateMode 2BCBB8C attaches the abilities of the next mode, none of which is casting.
    /// Each timer is at zero then, whatever was left. The triggers are not reset.
    pub fn attach(&mut self, mode: usize) {
        self.mode = mode;
        for ability in self.slots().abilities() {
            self.abilities[ability.0].attach(self.panel);
        }
    }
    /// The Attack slot, if its ability is ready, with its trigger if that searches now. It does not
    /// while it is not due (2B47110-18), nor for a stunned unit, which leaves it alone (2B67A04,
    /// 2B9DF58).
    pub fn poll_attack(&mut self, frame: u32) -> Option<(AbilityId, Option<TriggerId>)> {
        let (ability, trigger) = self.slots().attack?;
        if !self.abilities[ability.0].ready() {
            return None;
        }
        let searches = !self.stunned() && self.triggers[trigger.0].due(frame);
        Some((ability, searches.then_some(trigger)))
    }
    /// Entity.tauntLevel 27B49F0.
    pub fn taunt(&self) -> i32 {
        Fp::from_raw(self.panel.0[Panel::TAUNT]).round().as_int()
    }
}

#[derive(Clone)]
pub(crate) struct Character {
    pub unit: Unit,
    pub card: usize,
    /// Its hatred without taunt, fixed when it is built.
    pub built_hatred: Fp,
    pub tile: crate::stage::GridPosition,
    pub direction: u8,
    /// Entity.faceTo +8C, where it was last told to look.
    pub face_to: Vec2,
    pub born_remaining: Fp,
    /// Until when it stays in ATTACK without a target (AttackState +18): `_escapeTime` after the
    /// end of its last cast.
    pub escape: Fp,
    pub blocked: Vec<InstanceId>,
    pub search_in: u8,
    /// The side it blocks (blockSideMask 2B5C934), whichever it attacks. `None` on a tile where it
    /// blocks no one.
    pub blocks: Option<BattleSide>,
    pub height: f32,
    pub action: Action,
}
/// Character.States.State once deployed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Idle = 1,
    Attack = 2,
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
    pub(crate) const STUN: i32 = Action::Stun as i32;
    pub(crate) const DEAD: i32 = 6;
    pub(crate) const BORN: i32 = 7;

    /// Character.UpdateHatred 2B65E74, constants 2B6FD9C-CC: a later one has more, and each taunt
    /// level outweighs that. `count` is how many were built in this frame up to this one.
    pub fn built_hatred(count: i32, time: Fp) -> Fp {
        (Fp::from(count) + time * Fp::from(1000)).clamp(Fp::from(0), Self::TAUNT_GAP)
    }
    const TAUNT_GAP: Fp = Fp::from_float(3e8);
    pub fn hatred(&self) -> Fp {
        self.built_hatred + Fp::from(self.unit.taunt()) * Self::TAUNT_GAP
    }

    /// The state poll. BORN ends in STUN when the flag is set (2B71154); clearing leads to IDLE.
    pub fn tick(&mut self, dt: Fp) -> Option<(i32, i32)> {
        let from = self.state();
        if !self.located() {
            self.born_remaining = self.born_remaining - dt;
        }
        if self.unit.stunned() {
            self.action = Action::Stun;
        } else if self.action == Action::Stun {
            self.idle();
        }
        let to = self.state();
        (from != to).then_some((from, to))
    }
    /// The state change after a target search at `now` found `attacking` (2B73AF0).
    pub fn engage(&mut self, attacking: bool, now: Fp) -> Option<(i32, i32)> {
        let from = self.state();
        if attacking {
            self.action = Action::Attack;
        } else if self.action != Action::Idle && now >= self.escape {
            self.idle();
        }
        let to = self.state();
        (from != to).then_some((from, to))
    }
    /// Whether the state is IDLE or ATTACK, which choose attacks.
    pub fn acts(&self) -> bool {
        self.located() && self.action != Action::Stun
    }
    /// IDLE turns to the deployment direction unless it blocks (2B71340, 2B67C44).
    fn idle(&mut self) {
        self.action = Action::Idle;
        if self.blocked.is_empty() {
            self.face_deployment();
        }
    }
    fn face_deployment(&mut self) {
        self.face(self.deployment(), true);
    }
    /// The turn of Character.OnBorn (2B698D0-2B699F0): up and down lean to the side of `starts`.
    /// Without one the graphic stays on the side it was made with.
    pub fn face_born(&mut self, starts: Option<Ordering>) {
        let (x, y) = self.deployment();
        let to = match starts {
            Some(side) if x == 0. => norm((f32::from(side as i8) * 0.5, y)),
            _ => (x, y),
        };
        self.face(to, true);
    }
    fn deployment(&self) -> Vec2 {
        [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)][usize::from(self.direction)]
    }
    /// CharacterAnimator.OnFaceChanged (26A5E8C, 26A60F0). A cast that looks sideways keeps the
    /// front or back that shows (26A84B4); a `full` turn, idle or forced, shows the back only for
    /// up (26A8564-74, 26A6188-98).
    pub fn face(&mut self, to: Vec2, full: bool) {
        self.face_to = to;
        match parse_direction(to, 0.) {
            1 => self.unit.left = false,
            3 => self.unit.left = true,
            // MathUtil.LT and GT of floats (99EA7B8, 99EA740).
            _ if to.0.abs() > 0.2 + EPS => self.unit.left = to.0 < 0.,
            _ => (),
        }
        match parse_direction(to, 0.25) {
            0 => self.unit.back = true,
            1 | 3 if !full => (),
            _ => self.unit.back = false,
        }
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
    #[test]
    fn hp_zero_uses_strict_epsilon() {
        let mut panel = Panel([0; Panel::LEN]);
        panel.0[Panel::HP] = Fp::from(2).raw_value();
        let mut u = Unit::new(panel, PlayerSide::Default, BattleSide::Enemy, None);
        for (residue, expected) in [(42_949, 0), (42_950, 42_950)] {
            u.hp = Fp::from(1) + Fp::from_raw(residue);
            u.settle(Fp::from(1), DamageType::Physical);
            assert_eq!(u.hp, Fp::from_raw(expected));
        }
    }
    #[test]
    fn arts_applies_resistance_before_the_binary32_percent_factor() {
        let mut panel = Panel([0; Panel::LEN]);
        panel.0[Panel::HP] = Fp::from(1200).raw_value();
        panel.0[Panel::RES] = Fp::from(30).raw_value();
        let mut unit = Unit::new(panel, PlayerSide::Default, BattleSide::Enemy, None);
        unit.settle(Fp::from(500), DamageType::Arts);
        assert_eq!(unit.hp.raw_value(), 3_650_722_235_200);
    }
    #[test]
    fn a_heal_ignores_defences_and_stops_at_full_hp() {
        let mut panel = Panel([0; Panel::LEN]);
        for slot in [Panel::HP, Panel::DEF, Panel::RES] {
            panel.0[slot] = Fp::from(1000).raw_value();
        }
        let mut unit = Unit::new(panel, PlayerSide::Default, BattleSide::Ally, None);
        unit.hp = Fp::from(500);
        let (atk, missing) = (Fp::from(464), Fp::from(36));
        for (change, hp) in [(atk, 964), (missing, 1000), (Fp::from(0), 1000)] {
            let expected = Settled {
                calculated: atk,
                change,
                cancelled: None,
            };
            assert_eq!(unit.settle(atk, DamageType::Heal), expected);
            assert_eq!(unit.hp, Fp::from(hp));
        }
    }
    #[test]
    fn minimum_damage_and_overkill() {
        let mut panel = Panel([0; Panel::LEN]);
        panel.0[Panel::HP] = Fp::from(10).raw_value();
        panel.0[Panel::DEF] = Fp::from(227).raw_value();
        let mut unit = Unit::new(panel, PlayerSide::Default, BattleSide::Enemy, None);
        let floor = Fp::from_raw(27_917_287_840);
        let mut hit = |atk| {
            let settled = unit.settle(Fp::from(atk), DamageType::Physical);
            assert_eq!(settled.cancelled, None);
            (settled.calculated, settled.change)
        };
        assert_eq!(hit(130), (floor, -floor));
        assert_eq!(hit(400), (Fp::from(173), floor - Fp::from(10)));
        assert_eq!(unit.hp, Fp::from(0));
    }
}

//! Overrides of BasicSkill and its behaviours. The state machine and callbacks live on the owner.
use crate::engine::{
    Arg, BattleController as Battle, Blackboard, BlackboardValue, BuffEvent, Flag, Fp,
    InstanceId as Id, ObjectPtr, UnitEvent, Validator,
    ability::Channel,
    projectile::{Launch, Origin},
};
use crate::entity::{
    AbilityBuff, AbilityRef, Aim, Character, FinishReason, MountKind, Refusal, Registrant,
    Replaced, SkillBehaviour, SkillClass, SkillEvent,
};
mod ammo;
mod chen3;
pub(in crate::parts) mod kalts2;
mod ulpia;
use crate::read::{Fields, Log, Result, Rule::Skills, Unused};
use crate::stage::SkillType;
pub(crate) use ammo::Ammunition;
pub(super) use ammo::{AmmoChange, ammo, burst, counter, stones};
pub(super) use chen3::chen3;
use std::sync::Arc;
pub(super) use ulpia::{demetr, leaving, ulpia};

#[derive(Clone, Debug)]
struct MoveLikeRespawn {
    projectile: String,
    tile_ability: String,
    mount: MountKind,
    restore: i64,
    row: String,
    col: String,
    dir: String,
}
#[derive(Clone, Debug)]
struct MoveLikeState {
    projectile: Option<ObjectPtr>,
    tile: Option<crate::stage::GridPosition>,
    direction: u8,
}
pub(super) fn move_like_respawn(d: &mut dyn Fields) -> Result<Behaviour> {
    let projectile = d.word("_projectileKey")?.unwrap_or_default();
    let tile_ability = d.word("_tileSelectorAbilityName")?.unwrap_or_default();
    let mount = MountKind(d.number("_mountPointType", &[])? as u8);
    let class = MoveLikeRespawn {
        projectile,
        tile_ability,
        mount,
        restore: extra(d, "_restoreAbility")?,
        row: d.word("_locatedRowBBKey")?.unwrap_or_default(),
        col: d.word("_locatedColBBKey")?.unwrap_or_default(),
        dir: d.word("_locatedDirBBKey")?.unwrap_or_default(),
    };
    d.ignore(
        Unused::Native,
        &[
            "_availableValidator",
            "_attackCooldownProgress",
            "_buffWhenProjectileEmit",
            "_buildCheckParam",
            "_ignoreAdvancedBuildableMask",
            "_allowBuildOnNoneType",
            "_placeholderTokenKey",
            "_refreshTokenCardCooldown",
            "_placeholderTokenSpawnedBBKey",
            "_respawnFlagBBKey",
            "_respawnedInPlaceBBKey",
            "_inheritedSkillProgressBBKey",
            "_restoreBBKey",
            "_respawnTargetRowBBKey",
            "_respawnTargetColBBKey",
            "_originHPBBKey",
            "_respawnResetSharedBlackboard",
            "_keepTileSharedBlackboard",
            "_releaseTileSharedBlackboard",
            "_overrideModeIndex",
            "_ammoRemainingCountBBKey",
        ],
    );
    Ok(Arc::new(class))
}
impl MoveLikeRespawn {
    fn put(&self, b: &mut Battle, id: Id, key: &str, value: f32) {
        if !key.is_empty() {
            b.shared_data(id).put(key, BlackboardValue::Number(value));
        }
    }
    fn born(&self, b: &mut Battle, id: Id) {
        if b.shared_data(id).int(&self.row).is_none() {
            let at = b.character(id).tile;
            self.put(b, id, &self.row, at.row as f32);
            self.put(b, id, &self.col, at.col as f32);
            self.put(b, id, &self.dir, b.unit(id).direction as f32);
        }
    }
    fn emit(&self, b: &mut Battle, id: Id, state: &mut MoveLikeState) {
        let Some(selector) = b
            .named_ability(id, &self.tile_ability)
            .and_then(|a| b.ability_selector(&a))
        else {
            return;
        };
        let Some(tile) = b.find_tiles(&selector).into_iter().next() else {
            return;
        };
        let ability = b.main_skill(id);
        let data = b.projectile_data(&self.projectile);
        let Some(data) = data else { return };
        b.clear_blockees(id);
        let _ = b.interrupt_ability(&ability);
        let start = b.aim_at(id, self.mount);
        let target = Aim::Fixed(b.tile_point(tile));
        let Some(projectile) = b.launch(Launch {
            data: &data,
            from: Origin::Ability(ability),
            start,
            target,
        }) else {
            return;
        };
        state.projectile = Some(ObjectPtr::new(b, projectile));
        state.tile = Some(tile);
        state.direction = match (
            tile.row - b.character(id).tile.row,
            tile.col - b.character(id).tile.col,
        ) {
            (dr, dc) if dr.abs() >= dc.abs() && dr < 0 => 0,
            (dr, dc) if dr.abs() >= dc.abs() && dr > 0 => 2,
            (_, dc) if dc < 0 => 3,
            _ => 1,
        };
    }
    fn stop(&self, b: &mut Battle, id: Id, state: &mut MoveLikeState) {
        let Some(ptr) = state.projectile.take() else {
            return;
        };
        let Some(projectile) = ptr.lock(b) else {
            return;
        };
        if !b.shot(projectile).stopped {
            state.projectile = Some(ptr);
            return;
        }
        let Some(tile) = state.tile.take() else {
            return;
        };
        let direction = state.direction;
        let card = b.character(id).card_uid;
        let result = b.move_like_respawn(id, tile, direction, false, false);
        if let crate::engine::SpawnResult::Succeeded(Some(next)) = result {
            if self.restore != 0 {
                if let Some(a) = extra_ability(b, next, self.restore) {
                    let _ = b.cast_direct(&a, None, true);
                }
            }
        } else {
            let _ = card;
        }
    }
}
impl SkillBehaviour for MoveLikeRespawn {
    fn event(&self, b: &mut Battle, id: Id, _: usize, event: SkillEvent) {
        match event {
            SkillEvent::Init => b.skill_mut(id).state.own.add(MoveLikeState {
                projectile: None,
                tile: None,
                direction: 0,
            }),
            SkillEvent::Born => self.born(b, id),
            SkillEvent::Tick(_) => {
                let mut state = b.skill_mut(id).state.own.find::<MoveLikeState>().cloned();
                if let Some(mut state) = state.take() {
                    if state.projectile.is_some() {
                        self.stop(b, id, &mut state);
                    } else {
                        self.emit(b, id, &mut state);
                    }
                    if b.alive(id) {
                        if let Some(own) = b.skill_mut(id).state.own.find_mut::<MoveLikeState>() {
                            *own = state;
                        }
                    }
                }
            }
            SkillEvent::Leave => {
                if let Some(state) = b.skill_mut(id).state.own.find_mut::<MoveLikeState>() {
                    state.projectile = None;
                }
            }
            _ => {}
        }
    }
}

type Class = Arc<dyn SkillClass>;
type Behaviour = Arc<dyn SkillBehaviour>;
pub(crate) type Reader = fn(&mut dyn Fields) -> Result<Class>;
type PartReader = fn(&mut dyn Fields) -> Result<Behaviour>;
#[derive(Clone, Copy)]
pub(crate) enum BehaviourReader {
    Plain(PartReader),
    Validated(fn(&mut dyn Fields, Option<Validator>) -> Result<Behaviour>),
    Singles(PartReader, &'static [&'static str]),
    Stages(
        fn(&mut dyn Fields, [usize; 3]) -> Result<Behaviour>,
        [&'static str; 3],
    ),
}

fn auto(b: &mut Battle, id: Id) {
    if b.skill(id).kind == SkillType::Auto {
        b.automatic_skill(id);
    }
}
/// The path of an ability to which a skill refers; the loader has checked that it is one of the extra ones.
fn extra(d: &mut dyn Fields, name: &'static str) -> Result<i64> {
    let mut path = 0;
    d.below(name, &mut |link| {
        path = link.wide("m_PathID")?;
        Ok(())
    })?;
    Ok(path)
}
fn extra_ability(b: &Battle, id: Id, path: i64) -> Option<AbilityRef> {
    let own = b.skill(id).extra.iter().map(|key| &b.unit(id).parts[key.0]);
    own.into_iter()
        .find(|&a| b.ability(a).path == path)
        .cloned()
}
#[derive(Debug)]
struct Cast;
pub(super) fn cast(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Cast))
}
/// CastTokenSkill.UpdateSpRecovery 2A694C0 queries the card, not the deployed units.
#[derive(Debug)]
struct CastToken(bool);
pub(super) fn token(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(CastToken(d.truth("_stopSpWhenTokenIsFull")?)))
}
impl SkillClass for CastToken {
    fn stop_for_stock(&self, b: &Battle, id: Id) -> bool {
        self.0
            && b.related_card(id, true)
                .is_some_and(|c| b.card(c).stock == b.card(c).max_stack)
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        Cast.available(b, id)
    }
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        Cast.tick(b, id, dt);
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        Cast.do_cast(b, id, state)
    }
}
impl SkillClass for Cast {
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_available(id)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
}

/// The ordinary and fixed classes differ only in the two tick decisions, 2A70DBC/2A70E90.
#[derive(Debug)]
struct Next {
    cancel: bool,
    pre: Option<bool>,
}
pub(super) fn replace(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Next {
        cancel: d.truth("_cancelIfSearchTargetFailed")?,
        pre: None,
    }))
}
pub(super) fn fixed(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Next {
        cancel: d.truth("_cancelIfSearchTargetFailed")?,
        pre: Some(d.truth("_allowReplacementOnTick")?),
    }))
}
impl Next {
    fn register(&self, b: &mut Battle, id: Id) {
        let a = b.main_skill(id);
        let original = b
            .channel(id, Channel::Attack)
            .or_else(|| b.channel(id, Channel::Combat));
        let trigger = b.skill_trigger(id);
        b.register_replacement(
            id,
            Replaced {
                by: Registrant::Skill,
                ability: a.clone(),
                trigger,
                cancel_on_miss: self.cancel,
            },
        );
        if let Some(old) = original {
            let cooldown = b.ability(&old).cooldown;
            b.ability_mut(&a).cooldown = cooldown;
        } else {
            b.ability_mut(&a).cooldown.make_ready();
        }
    }
}
// NextAttackOrCombatSkill.DoTick checks neither attachment nor cooldown (2A6F26C).
fn next_target(b: &mut Battle, id: Id, pre: bool) -> bool {
    let a = b.main_skill(id);
    if b.skill(id).kind != SkillType::Auto || !b.active_category(&a) || b.affecting(&a) {
        return false;
    }
    if pre {
        if b.skill(id).state.pre_registered {
            if b.has_replacement(id, Registrant::Skill) {
                return false;
            }
            b.skill_mut(id).state.pre_registered = false;
        }
        if !b.skill_available(id)
            || [Channel::Attack, Channel::Combat].into_iter().any(|c| {
                b.raw_channel(id, c)
                    .is_some_and(|a| b.ability(&a).cast.active)
            })
        {
            return false;
        }
    }
    b.skill_trigger(id)
        .is_some_and(|t| b.search_trigger(&t, false))
}
fn ordinary_before(b: &mut Battle, id: Id) {
    if b.skill(id).kind != SkillType::Auto || !b.skill_available(id) {
        return;
    }
    if b.skill_trigger(id)
        .is_some_and(|t| !b.search_trigger(&t, true))
    {
        return;
    }
    b.cast_skill(id, false);
    b.reset_cooldown(&b.main_skill(id), false);
}
impl SkillClass for Next {
    fn next_attack(&self) -> bool {
        true
    }
    fn init(&self, _: &mut Battle, _: Id) {}
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_skill(id, false)
    }
    fn do_cast(&self, b: &mut Battle, id: Id, _: bool) -> bool {
        if b.has_replacement(id, Registrant::Skill) || !b.pay(id) {
            return false;
        }
        self.register(b, id);
        true
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        if self.pre == Some(false) || !next_target(b, id, self.pre.is_some()) {
            return;
        }
        if self.pre.is_none() {
            b.cast_skill(id, false);
        } else {
            self.register(b, id);
            b.skill_mut(id).state.pre_registered = b.has_replacement(id, Registrant::Skill);
        }
    }
    fn before(&self, b: &mut Battle, id: Id, _: Channel, a: &AbilityRef) -> bool {
        let own = b.main_skill(id);
        let pre = std::mem::take(&mut b.skill_mut(id).state.pre_registered);
        if pre && a != &own {
            b.cancel_replacement(id, Registrant::Skill);
        }
        if pre && a == &own && b.has_replacement(id, Registrant::Skill) {
            if b.skill_available(id) {
                if b.pay(id) {
                    b.cast_succeeds(id);
                    return true;
                }
                b.skill_event(id, SkillEvent::Failed);
            }
            b.cancel_replacement(id, Registrant::Skill);
            return false;
        }
        if a != &own {
            ordinary_before(b, id);
        }
        true
    }
    fn after(&self, b: &mut Battle, id: Id, _: Channel, a: &AbilityRef, _: FinishReason) {
        let own = b.main_skill(id);
        let update = a == &own && b.cancel_replacement(id, Registrant::Skill);
        b.reset_cooldown(&own, false);
        if update {
            b.update_recovery(id);
        }
    }
    fn finish(&self, b: &mut Battle, id: Id) {
        b.cancel_replacement(id, Registrant::Skill);
    }
}

#[derive(Debug)]
struct Addition;
pub(super) fn addition(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Addition))
}
impl SkillClass for Addition {
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        if next_target(b, id, false) {
            b.cast_skill(id, false);
        }
    }
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_skill(id, false)
    }
    fn next_attack(&self) -> bool {
        true
    }
    fn init(&self, _: &mut Battle, _: Id) {}
    fn before(&self, b: &mut Battle, id: Id, _: Channel, _: &AbilityRef) -> bool {
        if !b.ability(&b.main_skill(id)).attached {
            ordinary_before(b, id);
        }
        true
    }
    fn do_cast(&self, b: &mut Battle, id: Id, _: bool) -> bool {
        if !b.pay(id) {
            return false;
        }
        b.attach_main_skill(id);
        true
    }
    fn after(&self, b: &mut Battle, id: Id, _: Channel, _: &AbilityRef, _: FinishReason) {
        if b.ability(&b.main_skill(id)).attached {
            b.detach_ability(&b.main_skill(id));
            b.update_recovery(id);
        }
    }
}

#[derive(Debug)]
struct Passive {
    dummy: bool,
}
pub(super) fn passive(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Passive {
        dummy: d.truth("_attachInDummy")?,
    }))
}
impl SkillClass for Passive {
    fn init(&self, b: &mut Battle, id: Id) {
        if !b.unit(id).dummy || self.dummy {
            b.attach_main_skill(id);
        }
    }
    fn available(&self, _: &mut Battle, _: Id) -> bool {
        false
    }
    fn do_cast(&self, _: &mut Battle, _: Id, _: bool) -> bool {
        false
    }
}
#[derive(Debug)]
struct AutoPassive;
pub(super) fn auto_passive(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(AutoPassive))
}
impl SkillClass for AutoPassive {
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        !b.used_up(id) && b.ready(&b.main_skill(id)) && b.enough(id) && b.skill_owner_ready(id)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        if b.skill(id).kind == SkillType::Passive {
            b.automatic_skill(id);
        }
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
}
#[derive(Debug)]
struct Appear {
    locate: bool,
    multiple: bool,
}
pub(super) fn appear(d: &mut dyn Fields) -> Result<Class> {
    appearance(d, false)
}
pub(super) fn multi_appear(d: &mut dyn Fields) -> Result<Class> {
    appearance(d, true)
}
fn appearance(d: &mut dyn Fields, multiple: bool) -> Result<Class> {
    d.ignore(
        Unused::Battle,
        &["_overrideAudioSignalId", "_overrideStartEffect"],
    );
    Ok(Arc::new(Appear {
        locate: d.truth("_castOnLocate")?,
        multiple,
    }))
}
impl SkillClass for Appear {
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        let s = &b.skill(id).state;
        !s.appeared || self.multiple && s.pending_appear
    }
    fn born(&self, b: &mut Battle, id: Id) {
        if !self.locate {
            b.begin_skill(id);
        }
        b.skill_mut(id).state.pending_appear = false;
    }
    fn locate(&self, b: &mut Battle, id: Id) {
        if self.locate {
            b.begin_skill(id);
        }
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        if self.multiple && b.skill(id).state.pending_appear && b.skill_owner_ready(id) {
            b.stop_affect(&b.main_skill(id));
            b.skill_end(id);
            if b.begin_skill(id) {
                b.skill_mut(id).state.pending_appear = false;
            }
        }
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        let ok = b.cast_direct(&b.main_skill(id), b.skill_once(id, state), false);
        if ok {
            b.skill_mut(id).state.appeared = true;
        }
        ok
    }
}

#[derive(Debug)]
struct Attach {
    infinite: bool,
}
pub(super) fn attach(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Attach {
        infinite: d.truth("_isInfinity")?,
    }))
}
impl Attach {
    fn roots(b: &Battle, id: Id) -> Vec<AbilityRef> {
        std::iter::once(b.main_skill(id))
            .chain(
                b.skill(id)
                    .other_roots
                    .iter()
                    .map(|k| b.unit(id).parts[k.0].clone()),
            )
            .collect()
    }
    fn end(&self, b: &mut Battle, id: Id) {
        if !self.affecting(b, id) {
            return;
        }
        // 2A51174: detach in the same order, before recovery resumes.
        for a in Self::roots(b, id) {
            b.detach_ability(&a);
        }
        b.skill_mut(id).state.remaining = Fp::from(0);
        b.update_recovery(id);
        b.skill_end(id);
    }
}
impl SkillClass for Attach {
    // 2A52E3C collects only root components; 2A50FC4 passes the main ability to each.
    fn init(&self, b: &mut Battle, id: Id) {
        let targeting = b.targeting(&b.main_skill(id));
        for a in Self::roots(b, id) {
            if let Some(s) = b.ability_selector(&a) {
                b.reset_selector(&s, &targeting, None);
            }
        }
    }
    fn affecting(&self, b: &Battle, id: Id) -> bool {
        b.ability(&b.main_skill(id)).attached
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        !self.affecting(b, id) && !b.used_up(id) && b.basic_available(id)
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        if !b.pay(id) {
            return false;
        }
        // 2A52058: all roots are attached before OnSkillStart.
        for a in Self::roots(b, id) {
            b.attach_ability(&a, id, b.unit(id).dummy);
        }
        let time = b.skill(id).board.number("duration").unwrap_or(-1.);
        b.skill_mut(id).state.remaining = Fp::from_float(time);
        b.skill_start(id);
        if let Some(once) = b.skill_once(id, state) {
            once(b, &b.main_skill(id), FinishReason::Normal, false);
        }
        true
    }
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        if !b.alive(id) {
            return;
        }
        if !self.affecting(b, id) {
            auto(b, id);
        } else if !self.infinite {
            let left = b.skill(id).state.remaining - dt;
            b.skill_mut(id).state.remaining = left;
            if left <= Fp::from(0) {
                self.end(b, id);
            }
        }
    }
    fn finish(&self, b: &mut Battle, id: Id) {
        self.end(b, id);
    }
}

#[derive(Debug)]
struct Toggle {
    animated: bool,
    end: Option<String>,
    advanced: bool,
    mode: usize,
    down: Option<usize>,
    restart: bool,
    handled: bool,
}
pub(super) fn toggle(d: &mut dyn Fields) -> Result<Class> {
    read_toggle(d, false, false)
}
pub(super) fn end_toggle(d: &mut dyn Fields) -> Result<Class> {
    read_toggle(d, true, false)
}
pub(super) fn advanced_toggle(d: &mut dyn Fields) -> Result<Class> {
    read_toggle(d, true, true)
}
fn read_toggle(d: &mut dyn Fields, animated: bool, advanced: bool) -> Result<Class> {
    let end = if animated {
        d.ignore(
            Unused::Battle,
            &[
                "_endEffect",
                "_playExtraSignalAtSkillBegin",
                "_audioValidator",
                "_appendModeIndexToBeginAudioSignal",
            ],
        );
        d.word("_endAnim")?
    } else {
        None
    };
    if advanced {
        d.ignore(Unused::Battle, &["_useOnSkillFinishSignal"]);
    }
    let mode = d.whole("_switchToMode")? as usize;
    let down = d
        .truth("_switchToModeDown")?
        .then_some(d.whole("_downMode")? as usize);
    d.ignore(Unused::Battle, &["_skipAudioWhenToggleInternal"]);
    Ok(Arc::new(Toggle {
        animated,
        end,
        advanced,
        mode,
        down,
        restart: d.truth("_restartFSM")?,
        handled: d.truth("_useAbilityHandleToggle")?,
    }))
}
impl SkillClass for Toggle {
    fn begin_key(&self, b: &Battle, id: Id) -> Option<String> {
        if self.animated && b.skill(id).state.toggled {
            self.end.clone()
        } else {
            Cast.begin_key(b, id)
        }
    }
    fn clickable(&self, b: &Battle, id: Id) -> bool {
        !b.skill(id).state.beginning
    }
    fn can_cast_check(&self, b: &Battle, id: Id) -> bool {
        !(self.advanced && b.skill(id).state.toggled || b.skill(id).state.chanting())
    }
    fn before_begin(&self, b: &mut Battle, id: Id) {
        b.skill_mut(id).state.beginning = self.animated;
    }
    fn entered(&self, b: &mut Battle, id: Id) {
        b.skill_mut(id).state.beginning = false;
    }
    fn interrupted(&self, b: &mut Battle, id: Id) {
        self.entered(b, id);
    }
    fn ended(&self, b: &mut Battle, id: Id) {
        self.entered(b, id);
    }
    fn affecting(&self, b: &Battle, id: Id) -> bool {
        if self.advanced {
            b.skill(id).state.toggled
        } else {
            b.affecting(&b.main_skill(id))
        }
    }
    fn progress(&self, b: &Battle, id: Id) -> Option<Fp> {
        (self.advanced && b.skill(id).state.toggled).then_some(Fp::from(1))
    }
    fn discardable(&self, b: &Battle, id: Id) -> bool {
        self.advanced && b.skill(id).state.toggled && b.character(id).abnormal_state().is_none()
    }
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        self.entered(b, id);
        if b.skill(id).fields.switch {
            b.request_state(id, crate::entity::Character::SKILL);
            true
        } else {
            b.cast_skill(id, false)
        }
    }
    fn init(&self, _: &mut Battle, _: Id) {}
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        !b.used_up(id) && b.basic_available(id)
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        let on = !b.skill(id).state.toggled;
        if !(self.advanced && on || b.pay(id)) {
            return false;
        }
        let a = b.main_skill(id);
        if !self.handled {
            let mode = if !on {
                b.unit(id).default_mode
            } else if b.skill_faces_down(id) {
                self.down.unwrap_or(self.mode)
            } else {
                self.mode
            };
            b.switch_ability_mode(id, mode, false, self.restart, false);
        }
        b.skill_mut(id).state.toggled = on;
        if on {
            b.attach_main_skill(id);
        } else {
            b.detach_ability(&a);
        }
        b.notify_ability(&a, BuffEvent::ToggleSkillStart);
        b.emit(UnitEvent::ToggleSkill, id, Arg::On(on));
        if let Some(once) = b.skill_once(id, state) {
            once(b, &a, FinishReason::Normal, false);
        }
        true
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
    }
}

#[derive(Debug)]
struct Suspend {
    limit: i32,
    doze: bool,
    refresh: bool,
    protect: bool,
}
pub(super) fn suspend(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Suspend::read(d)?))
}
impl Suspend {
    fn read(d: &mut dyn Fields) -> Result<Self> {
        Ok(Self {
            limit: d.whole("_suspendableLimitedTimes")?,
            doze: d.truth("_discardableInDoze")?,
            refresh: d.truth("_checkFinishedBuffWhenStopAffect")?,
            protect: d.truth("_keepSkillStateWhenStunned")?,
        })
    }
}
impl SkillClass for Suspend {
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_available(id)
    }
    fn discardable(&self, b: &Battle, id: Id) -> bool {
        let u = b.unit(id);
        b.skill_affecting(id)
            && (self.limit < 0 || b.skill(id).state.count <= self.limit)
            && !u.stunned()
            && !u.has(Flag::Frozen)
            && !u.has(Flag::Levitate)
            && (self.doze || !u.has(Flag::Doze))
    }
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        if self.discardable(b, id) {
            b.discard_skill(id, self.refresh);
            true
        } else {
            b.begin_skill(id)
        }
    }
    fn protected(&self, b: &Battle, id: Id) -> bool {
        self.protect && b.skill_affecting(id) && b.unit(id).stunned()
            || b.skill(id).fields.protect && b.ability(&b.main_skill(id)).cast.predelay
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
    }
}

#[derive(Debug)]
struct Cost(Option<Retrigger>);
#[derive(Debug)]
struct Retrigger {
    key: String,
    limit: i32,
    interval: Fp,
    outside: bool,
    modes: Option<Vec<i32>>,
}
pub(super) fn cost(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Cost(None)))
}
pub(super) fn retrigger(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(
        Unused::Battle,
        &["_showRetriggerAbilityRange", "_logSimpleEventWhenRetrigger"],
    );
    let modes = if d.truth("_canRetriggerInSpecificMode")? {
        Some(d.members("_modes", &[], Skills("require mode indices"))?)
    } else {
        d.ignore(Unused::Native, &["_modes"]);
        None
    };
    Ok(Arc::new(Cost(Some(Retrigger {
        key: d.word("_retriggerCostKey")?.unwrap_or_default(),
        limit: d.whole("_maxRetriggerCount")?,
        interval: Fp::from(d.whole("_retriggerInterval")?),
        outside: d.truth("_allowRetriggerOutsideSkill")?,
        modes,
    }))))
}
// 2A72778: the secondary debit has all three shared bits, also on the main cast of this subtype.
const SECONDARY: u32 = 2 | 64 | 0x20000;
impl Retrigger {
    fn fire(&self, b: &mut Battle, id: Id, a: &AbilityRef) -> bool {
        let board = b.skill(id).board.clone();
        let cost = board.int(&self.key).unwrap_or(0).max(0);
        if cost != 0 && !b.modify_cost_with(Some(id), -cost, SECONDARY) {
            return false;
        }
        let s = &mut b.skill_mut(id).state;
        s.retriggers += 1;
        s.retrigger_left = if s.retriggers < board.int("max_retrigger_cnt").unwrap_or(self.limit) {
            board
                .number("retrigger_interval")
                .map(Fp::from_float)
                .unwrap_or(self.interval)
        } else {
            Fp::from(0)
        };
        let trigger = b.skill_trigger(id);
        let ok = if let Some(target) = trigger.as_ref().and_then(|t| b.trigger_target(t)) {
            b.cast_on(a, Some(target), None, true)
        } else if trigger.is_none() || b.skill(id).fields.no_target {
            b.cast_direct(a, None, true)
        } else {
            return false;
        };
        b.notify_ability(a, BuffEvent::SkillRetriggered);
        ok
    }
}
impl SkillClass for Cost {
    fn init(&self, b: &mut Battle, id: Id) {
        b.attach_main_skill(id);
        // 2A65644: only initialization clamps the value read from the skill board.
        let s = b.skill_mut(id);
        let cost = s.board.int("cost").or(s.state.required_cost).unwrap_or(0);
        s.state.required_cost = Some(cost.max(0));
        if let Some(k) = s.retrigger {
            let a = b.unit(id).parts[k.0].clone();
            b.attach_ability(&a, id, false);
        }
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        let cost = b.skill(id).state.required_cost.unwrap_or(0);
        b.game().is_some_and(|g| g.cost() >= cost) && b.cast_available(id)
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        let flags = |cost| match self.0 {
            None => 0x40000,
            // 2A72778: with no cost it sets none of its bits.
            Some(_) if cost == 0 => 0,
            Some(_) => SECONDARY,
        };
        let ok = b.cast_main(id, state, Some(&flags));
        if ok && std::mem::take(&mut b.skill_mut(id).state.retrigger_pending) {
            if let (Some(r), Some(k)) = (&self.0, b.skill(id).retrigger) {
                r.fire(b, id, &b.unit(id).parts[k.0].clone());
            }
        }
        ok
    }
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        auto(b, id);
        let s = &mut b.skill_mut(id).state;
        s.retrigger_left = (s.retrigger_left - dt).max(Fp::from(0));
    }
    fn ended(&self, b: &mut Battle, id: Id) {
        if let Some(k) = b.skill(id).retrigger {
            let state = &mut b.skill_mut(id).state;
            state.retriggers = 0;
            state.retrigger_left = Fp::from(0);
            b.stop_affect(&b.unit(id).parts[k.0].clone());
        }
    }
    fn finish(&self, b: &mut Battle, id: Id) {
        if let Some(k) = b.skill(id).retrigger {
            b.detach_ability(&b.unit(id).parts[k.0].clone());
        }
    }
    fn retrigger(&self, b: &mut Battle, id: Id) -> bool {
        let Some(r) = &self.0 else { return false };
        if !(r.outside && self.available(b, id) || b.skill_affecting(id))
            || !b.skill_owner_ready(id)
        {
            return false;
        }
        let s = b.skill(id);
        let outside = r.outside && !b.skill_affecting(id);
        let mut cost = s.board.int(&r.key).unwrap_or(0).max(0);
        // 2A71190: an outside retrigger needs both amounts, debited separately.
        if outside {
            cost = cost.wrapping_add(s.state.required_cost.unwrap_or(0));
        }
        if b.game().is_none_or(|g| g.cost() < cost)
            || s.state.retriggers >= s.board.int("max_retrigger_cnt").unwrap_or(r.limit)
        {
            return false;
        }
        let Some(k) = s.retrigger else { return false };
        let a = b.unit(id).parts[k.0].clone();
        if !b.ready(&a)
            || s.state.retrigger_left.above(Fp::from(0))
            || r.modes
                .as_ref()
                .is_some_and(|m| !m.contains(&(b.unit(id).mode as i32)))
        {
            return false;
        }
        if outside {
            b.skill_mut(id).state.retrigger_pending = true;
            let ok = self.use_skill(b, id);
            if !ok {
                b.skill_mut(id).state.retrigger_pending = false;
            }
            return ok;
        }
        r.fire(b, id, &a)
    }
}

fn give(b: &mut Battle, id: Id, i: usize, range: std::ops::Range<usize>, track: bool) {
    let board = b.skill(id).board.clone();
    let source = crate::entity::AbilityPtr::new(b, &b.main_skill(id));
    for index in range {
        let data = b.skill(id).behaviours[i].1.buffs[index].clone();
        let buff = b.new_buff(
            id,
            Some(id),
            &AbilityBuff {
                data,
                board: board.clone(),
            },
            Some(&source),
        );
        if let Some(buff) = buff.filter(|_| track) {
            b.skill_mut(id).behaviours[i].1.given.push(buff);
        }
    }
}
fn clear(b: &mut Battle, id: Id, i: usize) {
    for buff in std::mem::take(&mut b.skill_mut(id).behaviours[i].1.given) {
        b.remove_buff(buff);
    }
}
#[derive(Debug)]
struct FireRainSlot;
pub(super) fn fire_rain(_: &mut dyn Fields) -> Result<Behaviour> {
    Ok(Arc::new(FireRainSlot))
}
impl SkillBehaviour for FireRainSlot {
    fn environment(&self) -> Option<&'static str> {
        Some(crate::stage::effects::FIRE_RAIN)
    }
    // 2A5EFDC, 2A5F254: a failed second cast must not release a still active skill.
    fn event(&self, b: &mut Battle, id: Id, _: usize, event: SkillEvent) {
        match event {
            SkillEvent::Start => b.fire_rain_slot(id, true),
            SkillEvent::Assign | SkillEvent::End | SkillEvent::Leave => b.fire_rain_slot(id, false),
            SkillEvent::Failed
                if !b.ability(&b.main_skill(id)).cast.active && !b.skill_affecting(id) =>
            {
                b.fire_rain_slot(id, false)
            }
            _ => {}
        }
    }
}
/// FeverCommonBehaviour outside a fever. Joining one has no class yet, so that ends the battle.
#[derive(Debug)]
struct Fever {
    key: String,
    starts: bool,
    cooldown: bool,
    validator: Option<Validator>,
}
pub(super) fn fever(d: &mut dyn Fields, validator: Option<Validator>) -> Result<Behaviour> {
    // Only a fever makes native use them.
    d.ignore(
        Unused::Native,
        &[
            "_leaveFeverWhenSkillEnd",
            "_skipSkillStateTickJoinFever",
            "_buffAfterFever",
            "_continusCastWhenInFever",
            "_updateCoolDownIfInterrupt",
        ],
    );
    Ok(Arc::new(Fever {
        validator,
        key: d.word("_feverKey")?.unwrap_or_default(),
        starts: d.truth("_tryJoinFeverOnSkillStart")?,
        cooldown: d.truth("_updateAbilityCooldown")?,
    }))
}
impl SkillBehaviour for Fever {
    fn event(&self, b: &mut Battle, id: Id, _: usize, event: SkillEvent) {
        match event {
            // 2A5C24C: alongside the skill's other validators.
            SkillEvent::Assign => {
                if let Some(v) = &self.validator {
                    b.set_validator(&b.main_skill(id), v);
                }
            }
            // 2A5C410: Validate(owner) gates the fever attempt, not the cast.
            SkillEvent::Succeed if self.starts => {
                if self
                    .validator
                    .as_ref()
                    .is_some_and(|v| !b.validator_takes(v, &b.main_skill(id), id, false))
                {
                    return;
                }
                b.change_fever(&self.key, id, None);
            }
            // 2A5C578, whether there was a fever or not.
            SkillEvent::End if self.cooldown => {
                let time = Fp::from_float(b.skill(id).duration);
                b.update_cooldown(&b.main_skill(id), time, false, false);
            }
            _ => {}
        }
        // 2A5B3B0 and 2A5B1D0 join one that runs, at the latest when the own skill is over.
        if matches!(event, SkillEvent::Succeed | SkillEvent::Tick(_))
            && b.fever(&self.key).is_some_and(|(_, active)| active)
        {
            let rule = Skills("no registered behaviour for a skill in a fever");
            let refuse =
                |log: &Log| Err(log.refuse("skill".as_ref(), "FeverCommonBehaviour", rule));
            let error = Log::load::<()>(refuse).unwrap_err();
            b.refuse_mode(id, b.unit(id).mode, Refusal(Arc::new(error)));
        }
    }
}
#[derive(Debug)]
struct During;
#[derive(Debug)]
struct After;
pub(super) fn during(_: &mut dyn Fields) -> Result<Behaviour> {
    Ok(Arc::new(During))
}
pub(super) fn after(_: &mut dyn Fields) -> Result<Behaviour> {
    Ok(Arc::new(After))
}
impl SkillBehaviour for During {
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        if matches!(event, SkillEvent::Start | SkillEvent::End) {
            clear(b, id, i);
        }
        if event == SkillEvent::Start {
            give(b, id, i, 0..b.skill(id).behaviours[i].1.buffs.len(), true);
        }
    }
}
impl SkillBehaviour for After {
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        let part = &mut b.skill_mut(id).behaviours[i].1;
        match event {
            SkillEvent::Start => part.armed = true,
            SkillEvent::End if std::mem::take(&mut part.armed) => {
                let len = part.buffs.len();
                give(b, id, i, 0..len, false);
            }
            _ => {}
        }
    }
}
#[derive(Debug)]
struct ModifySp {
    cost: i32,
    kind: Option<i32>,
    reset: bool,
}
pub(super) fn modify_sp(d: &mut dyn Fields) -> Result<Behaviour> {
    let kind = d.truth("_modifySpType")?.then_some(d.whole("_spType")?);
    Ok(Arc::new(ModifySp {
        cost: d.whole("_spCost")?,
        kind,
        reset: d.truth("_resetWhenSkillEnd")?,
    }))
}
impl SkillBehaviour for ModifySp {
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        if event == SkillEvent::Succeed {
            let mut config = b.skill(id).config;
            b.skill_mut(id).behaviours[i].1.saved.get_or_insert(config);
            config.cost = b.skill(id).board.int("sp").unwrap_or(self.cost);
            if let Some(kind) = self.kind {
                config.kinds = kind;
            }
            b.update_sp_data(id, config, self.kind.is_none());
        } else if event == SkillEvent::Leave || event == SkillEvent::End && self.reset {
            if let Some(old) = b.skill_mut(id).behaviours[i].1.saved.take() {
                b.update_sp_data(id, old, self.kind.is_none());
            }
        }
    }
}
use crate::engine::PeriodicTimer;
use crate::entity::ProgressAction;

#[derive(Debug)]
struct SubTalents;
/// ReadySkillEffect
#[derive(Debug)]
struct Ready;
impl SkillBehaviour for Ready {
    fn event(&self, _: &mut Battle, _: Id, _: usize, _: SkillEvent) {}
}
pub(super) fn ready(d: &mut dyn Fields) -> Result<Behaviour> {
    // 2E33340, 2E335C4: when its effects come and go.
    d.ignore(Unused::Battle, &["_effects", "_stopBeforeCast"]);
    Ok(Arc::new(Ready))
}
pub(super) fn subtalents(_: &mut dyn Fields) -> Result<Behaviour> {
    Ok(Arc::new(SubTalents))
}
impl SkillBehaviour for SubTalents {
    fn owns_subtalents(&self) -> bool {
        true
    }
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        for k in b.skill(id).behaviours[i].1.sub.clone() {
            let a = b.unit(id).parts[k.0].clone();
            match event {
                SkillEvent::Postprocess => b.activate_ability(&a, false),
                SkillEvent::Start if !b.unit(id).dummy && !b.ability(&a).attached => {
                    b.activate_ability(&a, true);
                    b.attach_ability(&a, id, false);
                }
                SkillEvent::End if b.ability(&a).attached => {
                    b.detach_ability(&a);
                    b.activate_ability(&a, false);
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug)]
struct Progress {
    inherit: String,
    progress: String,
    duration: String,
    respawn: String,
    in_place: String,
    reset: Blackboard,
    add: Blackboard,
    remove: Blackboard,
}
pub(super) fn progress(d: &mut dyn Fields) -> Result<Behaviour> {
    let mut key = |k| d.word(k).map(Option::unwrap_or_default);
    let hook = Progress {
        inherit: key("_inherateProgressFromSharedBlackboardBBKey")?,
        progress: key("_skillProgressBBKey")?,
        duration: key("_skillDurationBBKey")?,
        respawn: key("_respawnBBKey")?,
        in_place: key("_respawnInPlaceBBKey")?,
        reset: crate::parts::buff::data_pairs(d, "_resetBlackboard")?,
        add: crate::parts::buff::data_pairs(d, "_addRespawnBlackboard")?,
        remove: crate::parts::buff::data_pairs(d, "_removeRespawnBlackboard")?,
    };
    Ok(Arc::new(hook))
}
impl Progress {
    fn reset(&self, board: &mut Blackboard) {
        for key in [&self.respawn, &self.in_place, &self.progress, &self.inherit] {
            board.put(key, BlackboardValue::Number(0.));
        }
        board.assign(&self.reset);
    }
}
impl SkillBehaviour for Progress {
    fn progress(&self, b: &mut Battle, id: Id, i: usize, action: ProgressAction) -> Option<bool> {
        let progress = match action {
            ProgressAction::Lock => {
                b.skill_mut(id).state.locked_progress = Some(b.skill_progress(id));
                b.skill_mut(id).state.progress_timer = None;
                return Some(true);
            }
            ProgressAction::Unlock => {
                let Some(p) = b.skill(id).state.locked_progress else {
                    return Some(true);
                };
                p
            }
            ProgressAction::Restore => {
                if !b.shared_data(id).truth(&self.inherit).unwrap_or(false) {
                    return Some(false);
                }
                let Some(duration) = b.skill(id).board.number(&self.duration) else {
                    return Some(false);
                };
                b.skill_mut(id).state.remaining = Fp::from_float(duration);
                let value = b.shared_data(id).number(&self.progress).unwrap_or_default();
                Fp::from_float(value)
            }
        };
        let state = &mut b.skill_mut(id).state;
        let mut timer = PeriodicTimer::new(state.remaining);
        timer.remaining = timer.period * progress;
        state.locked_progress = Some(progress);
        state.progress_timer = Some(timer);
        if matches!(action, ProgressAction::Restore) {
            give(b, id, i, 0..1, false);
            self.reset(b.shared_data(id));
        }
        Some(true)
    }
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        match event {
            SkillEvent::Start => {
                b.skill_mut(id).state.remaining = b.ability(&b.main_skill(id)).cooldown.remaining;
                b.skill_mut(id).state.progress_timer = None;
            }
            SkillEvent::End | SkillEvent::Leave => {
                let state = &mut b.skill_mut(id).state;
                if state.progress_timer.take().is_some() {
                    state.locked_progress = None;
                }
                if event == SkillEvent::Leave {
                    if b.unit(id).finish_reason == Some(crate::engine::Reason::MoveLikeRespawnSelf)
                    {
                        let board = b.shared_data(id);
                        let in_place = board.truth(&self.in_place).unwrap_or(false);
                        board.assign(if in_place { &self.add } else { &self.remove });
                        b.exclude_from_tile_reset(id, in_place);
                    } else {
                        self.reset(b.shared_data(id));
                    }
                }
            }
            SkillEvent::Tick(dt) => {
                let state = &mut b.skill_mut(id).state;
                let Some(timer) = &mut state.progress_timer else {
                    return;
                };
                timer.update(dt);
                state.locked_progress = Some(Fp::from(1) - timer.progress());
                if timer.ready() {
                    state.progress_timer = None;
                    state.locked_progress = None;
                    b.reset_cooldown(&b.main_skill(id), false);
                    b.stop_skill(id);
                    give(b, id, i, 1..2, false);
                }
            }
            _ => {}
        }
    }
}

mod chant;
pub(crate) use chant::Chant;
pub(super) use chant::{chant, projectile_chant};

//! Nodes that act on a unit, its skill or its abilities.
use super::{ABILITY, MODE, Site, one_of, require, target, wants};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{Arg, BattleController, BattleEvent, Reason};
use crate::entity::BattleSide;
use crate::read::Rule::{Abilities, Cards, Data, Enemies, Waves};
use crate::read::{Object, Result, Unused};

/// The entry that Knockback reads (327A4BC).
const FORCE: &str = "force";

/// Knockback 327A3D8.
#[derive(Debug)]
struct Knockback {
    source: ActionTargetType,
    target: ActionTargetType,
}

pub(in crate::parts) fn knockback(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let forces = site.t.check_forces(site.user.log);
    let (source, target) = (target(node, "_source"), target(node, "_target"));
    require(node, Enemies, wants! { "_useSourceDirection": "false" });
    // Only with the direction of the source.
    node.ignore(Unused::Native, &["_decreaseForceLevelWhenNotInDirection"]);
    forces?;
    Ok(Box::new(Knockback {
        source: source?,
        target: target?,
    }))
}

impl ActionNode for Knockback {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let source = battle.action_target(snapshot, self.source);
        // Only an enemy moves (327A51C).
        let target = battle.action_target(snapshot, self.target);
        let target = target.filter(|&id| battle.is_enemy(id));
        let Some((source, target)) = source.zip(target) else {
            return false;
        };
        let force = battle.board(board).int(FORCE).unwrap_or(0);
        battle.push(source, target, force)
    }
}

/// SwitchMode 31D7184.
#[derive(Debug)]
struct SwitchMode {
    target: ActionTargetType,
    index: i32,
    from_board: bool,
    /// `_restoreDefault`, before which the index does not count (31D7300).
    default: bool,
    restart: bool,
}

pub(in crate::parts) fn switch_mode(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let (restart, default) = (node.bool("_restartFSM"), node.bool("_restoreDefault"));
    let (from_board, index) = (
        node.bool("_loadModeFromBlackboard"),
        node.get("_modeIndex")?,
    );
    let (restart, default, from_board) = (restart?, default?, from_board?);
    // Only its own operator has modes that loading has read.
    if !site.to.own {
        let rule = "require a buff on the operator itself";
        return Err(node.reject("$type", Abilities(rule)));
    }
    let own = index.int()?;
    if !default {
        let written = site.board.int(MODE).filter(|_| from_board);
        if let Ok(mode) = usize::try_from(written.unwrap_or(own)) {
            site.t.modes.push((index.path, mode));
        }
    }
    Ok(Box::new(SwitchMode {
        target: target?,
        index: own,
        from_board,
        default,
        restart,
    }))
}

impl ActionNode for SwitchMode {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let written = || battle.board(board).int(MODE);
        let index = self
            .from_board
            .then(written)
            .flatten()
            .unwrap_or(self.index);
        let mode = if self.default {
            Some(battle.unit(target).default_mode)
        } else {
            usize::try_from(index).ok()
        };
        // Unit.SwitchMode does nothing for an index without a mode (2BC7A1C-30).
        if let Some(mode) = mode.filter(|&mode| battle.unit(target).other_mode(mode).is_some()) {
            battle.switch_ability_mode(
                target,
                mode,
                false,
                self.restart && battle.alive_or_reborn(target),
                false,
            );
        }
        true
    }
}

/// TriggerAbility 3302554.
#[derive(Debug)]
struct TriggerAbility {
    /// The search name, unless the board has one (33027B8).
    name: Option<String>,
    /// `_castDirectly`. Without it the cast is one on the owner as its target.
    directly: bool,
    /// `_useCastResult`: a cast that is refused counts as a failure.
    counts: bool,
    /// `_notInterruptAbilityIfCasting`.
    waits: bool,
    /// `_checkCanUseAblityFlag`.
    asks: bool,
}

pub(in crate::parts) fn trigger_ability(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // Those of the operator that is being read are the only ones known by name.
    if !site.to.own {
        let rule = "require a buff on the operator itself";
        node.reject("$type", Abilities(rule));
    }
    let wants = wants! {
        "_ownerType": "\"BUFF_OWNER\"",
        "_targetType": "\"BUFF_OWNER\"",
        "_useFirstActiveAbility": "false",
        "_triggerHostAbility": "false",
    };
    require(node, Abilities, wants);
    let (counts, waits) = (
        node.bool("_useCastResult"),
        node.bool("_notInterruptAbilityIfCasting"),
    );
    let asks = node.bool("_checkCanUseAblityFlag");
    let directly = node.get("_castDirectly");
    let own = node.get("_abilityName")?;
    let name = own.nullable_string()?;
    let asked = site.board.text(ABILITY).or(name);
    let mut abilities = site.t.own.abilities.as_ref().map_err(|&e| e)?.iter();
    let named = abilities.find(|own| own.name.is_some() && own.name.as_deref() == asked);
    let rule = Abilities("require the search name of one ability, which a node can cast");
    // An empty one casts nothing (33027C4).
    if (named.is_none() || abilities.any(|a| a.name.as_deref() == asked))
        && asked.is_some_and(|name| !name.is_empty())
    {
        own.reject(rule);
    }
    let directly = directly?;
    let direct = directly.bool()?;
    let aims = named.is_some_and(|named| !named.buffs) && !direct;
    let rule = "require true, but for an ActiveBuffAbility";
    directly.check(!aims, Abilities(rule));
    Ok(Box::new(TriggerAbility {
        name: name.map(str::to_owned),
        directly: direct,
        counts: counts?,
        waits: waits?,
        asks: asks?,
    }))
}

impl ActionNode for TriggerAbility {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// CastToTarget 268D79C asks whether the ability is ready (268D9C0) before it cleans up after the
    /// last cast, CastDirectly 268DC1C does not.
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(owner) = battle.action_target(snapshot, ActionTargetType::BuffOwner) else {
            return false;
        };
        if self.asks && !battle.unit(owner).can_attack() {
            return false;
        }
        let written = battle.board(board).text(ABILITY);
        let name = written.or(self.name.as_deref());
        let named = name.and_then(|name| battle.named_ability(owner, name));
        let Some(ability) = named else {
            return false;
        };
        if self.waits && battle.ability(&ability).cast.active {
            return false;
        }
        let casts = if self.directly {
            battle.cast_direct(&ability, None, true)
        } else {
            let cast = battle.cast_on(&ability, Some(owner), None, true);
            if cast {
                let uid = battle.instance_uid(owner);
                let cooldown = battle.ability(&ability).cooldown.remaining.raw_value();
                battle.record(crate::trace::Event::Cast {
                    uid,
                    target: uid,
                    cooldown,
                });
            }
            cast
        };
        casts || !self.counts
    }
}

/// InterruptCharacterSkill 31D7F24.
#[derive(Debug)]
struct InterruptCharacterSkill {
    from: ActionTargetType,
    leave: bool,
    interrupt: bool,
    reset: bool,
    always: bool,
}

pub(in crate::parts) fn interrupt_skill(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(InterruptCharacterSkill {
        from: target(node, "_charFrom")?,
        leave: node.bool("_switchOutFromSkillState")?,
        interrupt: node.bool("_interruptSkillSelf")?,
        reset: node.bool("_resetAbilityCooldown")?,
        always: node.bool("_resetAbilityCooldownIgnoreAffecting")?,
    }))
}

impl ActionNode for InterruptCharacterSkill {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.operator(snapshot, self.from) else {
            return false;
        };
        // 31D7F24: ignore-affecting is an independent reset, even after the first one.
        if battle.has_skill(id) {
            let a = battle.main_skill(id);
            if battle.skill_affecting(id) {
                if self.interrupt {
                    battle.interrupt_skill(id);
                }
                battle.stop_affect(&a);
                if self.reset {
                    battle.reset_cooldown(&a, false);
                }
            }
            if self.always {
                battle.reset_cooldown(&a, false);
            }
        }
        if self.leave && battle.character(id).state() == crate::entity::Character::SKILL {
            battle.request_state(id, crate::entity::StateMachine::DEFAULT);
        }
        true
    }
}

/// OnRallyPointLikeReborn 3341B7C.
#[derive(Debug)]
struct OnRallyPointLikeReborn {
    target: ActionTargetType,
}

pub(in crate::parts) fn reborn(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType")?;
    Ok(Box::new(OnRallyPointLikeReborn { target }))
}

impl ActionNode for OnRallyPointLikeReborn {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.operator(snapshot, self.target) else {
            return false;
        };
        battle.rejoin_auras(id);
        // 3341D6C.
        battle.emit(BattleEvent::RallypointlikeSwitch, id, Arg::Nothing);
        true
    }
}

/// ClearCharacterSp 3330C8C.
#[derive(Debug)]
struct ClearCharacterSp {
    from: ActionTargetType,
    /// `_forceFlag`.
    force: bool,
}

pub(in crate::parts) fn clear_sp(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (from, force) = (target(node, "_charFrom"), node.bool("_forceFlag"));
    Ok(Box::new(ClearCharacterSp {
        from: from?,
        force: force?,
    }))
}

impl ActionNode for ClearCharacterSp {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.operator(snapshot, self.from) else {
            return false;
        };
        battle.clear_sp(id, self.force);
        true
    }
}

/// SpShowBuff 31C03B4. It has no effect in a battle: it only chooses what the interface shows. Whom it
/// means still decides whether the nodes after it run.
#[derive(Debug)]
struct SpShowBuff {
    target: ActionTargetType,
}

pub(in crate::parts) fn sp_show_buff(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let shows = &[
        "_spShowBuffKey",
        "_isSelf",
        "_isSkillCountDown",
        "_advancedShowType",
    ];
    node.ignore(Unused::Battle, shows);
    let target = target(node, "_targetType")?;
    Ok(Box::new(SpShowBuff { target }))
}

impl ActionNode for SpShowBuff {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        battle.action_target(snapshot, self.target).is_some()
    }
}

/// How an InstantKill ends a unit.
#[derive(Debug)]
enum End {
    /// `_noReason`: FinishWithNoReason 27B94BC.
    Other,
    /// `_markReachExit`, with `_switchState`.
    Exit(bool),
    /// With `_noSource`.
    Suicide(bool, bool),
}

/// InstantKill 322B0C8.
#[derive(Debug)]
struct InstantKill {
    /// None is the source of the list (`_killSource`).
    target: Option<ActionTargetType>,
    end: End,
}

pub(in crate::parts) fn instant_kill(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // Only a token is a rally point.
    let rule = "require false before T11";
    if let Ok(rally) = node.get("_withdrawIfRallyPoint") {
        rally.check(rally.value == false, Cards(rule));
    }
    node.ignore(Unused::Native, &["_resultIfInRallyPointMode"]);
    let target = if node.bool("_killSource")? {
        node.ignore(Unused::Native, &["_targetType"]);
        None
    } else {
        Some(target(node, "_targetType")?)
    };
    let suicide = ["_noSource", "_skipReborn"];
    let end = if node.bool("_noReason")? {
        node.ignore(Unused::Native, &["_markReachExit", "_switchState"]);
        node.ignore(Unused::Native, &suicide);
        End::Other
    } else if node.bool("_markReachExit")? {
        node.ignore(Unused::Native, &suicide);
        End::Exit(node.bool("_switchState")?)
    } else {
        node.ignore(Unused::Native, &["_switchState"]);
        let [no_source, skips] = suicide;
        End::Suicide(node.bool(no_source)?, node.bool(skips)?)
    };
    Ok(Box::new(InstantKill { target, end }))
}

impl ActionNode for InstantKill {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// Its result is whether the unit is still alive (322B360).
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = match self.target {
            Some(target) => battle.action_target(snapshot, target),
            None => snapshot.source,
        };
        let Some(id) = target else {
            return false;
        };
        match self.end {
            End::Other => battle.finish_me(id, Reason::Other),
            End::Exit(switches) => battle.reach_exit(id, switches),
            End::Suicide(no_source, skip) => battle.suicide(id, no_source, skip),
        }
        battle.alive(id)
    }
}

/// SetDisappear 334D858.
#[derive(Debug)]
struct SetDisappear {
    target: ActionTargetType,
    on: bool,
}

pub(in crate::parts) fn set_disappear(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, on) = (target(node, "_targetType"), node.bool("_isDisappear"));
    Ok(Box::new(SetDisappear {
        target: target?,
        on: on?,
    }))
}

impl ActionNode for SetDisappear {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// Only an enemy does (334D930).
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let Some(id) = target.filter(|&id| battle.is_enemy(id)) else {
            return false;
        };
        battle.set_disappeared(id, self.on);
        true
    }
}

/// The entry that SwitchSide reads (334B27C).
const SIDE: &str = "value";
/// Of SideType (cs 1022279), those that a unit can be on.
const SIDES: [(&str, BattleSide); 3] = [
    ("ALLY", BattleSide::Ally),
    ("ENEMY", BattleSide::Enemy),
    ("NEUTRAL", BattleSide::Neutral),
];

/// SwitchSide 334B168.
#[derive(Debug)]
struct SwitchSide {
    target: ActionTargetType,
    side: BattleSide,
}

pub(in crate::parts) fn switch_side(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let side = one_of(node, "_sideType", &SIDES, Data("require one side"));
    let rule = "require false before T13";
    for name in ["_alwaysShowEnemyHp", "_markEnemyKilled"] {
        if let Ok(field) = node.get(name) {
            field.check(field.value == false, Waves(rule));
        }
    }
    let written = site.board.int(SIDE);
    if written.is_some_and(|written| BattleSide::from_mask(written).is_none()) {
        return Err(node.reject(
            "_sideType",
            Data("require an entry `value` that is one side"),
        ));
    }
    Ok(Box::new(SwitchSide {
        target: target?,
        side: side?,
    }))
}

impl ActionNode for SwitchSide {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// It never fails.
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        if let Some(id) = battle.action_target(snapshot, self.target) {
            let written = battle.board(board).int(SIDE);
            let side = written.and_then(BattleSide::from_mask);
            battle.switch_side(id, side.unwrap_or(self.side));
        }
        true
    }
}

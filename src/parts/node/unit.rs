//! Nodes that act on a unit, its skill or its abilities.
use super::{ABILITY, MODE, Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{
    Arg, BattleController, BlackboardValue, Forces, Fp, InstanceId, Reason, UnitEvent,
    ability::Channel,
};
use crate::entity::{AbilityRef, BattleSide, parse_direction};
use crate::math::{DIRECTIONS, EPS, nds};
use crate::read::Rule::{Abilities, Data};
use crate::read::{Fields, Object, Result, Unused};
use crate::stage::map::MotionMode;

/// CheckManhattanDistance 32EA514, GridPosition.manhattan 4155B54.
#[derive(Debug)]
enum Manhattan {
    Check(i32, i32),
    Assign(ActionTargetType, ActionTargetType, String),
}

#[derive(Debug)]
struct RestartAura(ActionTargetType, u8, bool);

pub(in crate::parts) fn restart_aura(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    for field in [
        "_dealWithGlobalAuraAbility",
        "_dealWithNonPhysicsAuraAbility",
    ] {
        if n.bool(field)? {
            return Err(n.reject(field, Data("require a collider-based aura restart")));
        }
    }
    Ok(Box::new(RestartAura(
        target(n, "_target")?,
        one_of(
            n,
            "_sideType",
            crate::parts::target::options::SIDES,
            Data("require a SideType"),
        )? as u8,
        n.bool("_dealWithAuraAbility")?,
    )))
}
impl ActionNode for RestartAura {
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
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        // 3301C08: retiring a contact can change the attachment list.
        if self.2 {
            for a in b.unit(id).attached.clone() {
                crate::parts::ability::aura::restart(b, &a, id, self.1);
            }
        }
        true
    }
}

pub(in crate::parts) fn manhattan(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Manhattan::Check(
        n.int("_minDist")?,
        n.int("_maxDist")?,
    )))
}

pub(in crate::parts) fn assign_manhattan(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Manhattan::Assign(
        target(n, "_sourceType")?,
        target(n, "_targetType")?,
        n.word("_blackboardKey")?.unwrap_or_default(),
    )))
}

impl ActionNode for Manhattan {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let pair = match self {
            Self::Check(..) => s.source.zip(s.target),
            // 31A1C14: the two targets are independent of snapshot.source and snapshot.target.
            Self::Assign(_, _, key) if key.is_empty() => return false,
            Self::Assign(from, to, _) => b.action_target(s, *from).zip(b.action_target(s, *to)),
        };
        let Some((from, to)) = pair else { return false };
        let (a, z) = (b.grid(from), b.grid(to));
        let d = a.row.abs_diff(z.row).wrapping_add(a.col.abs_diff(z.col)) as i32;
        match self {
            Self::Check(min, max) => d >= *min && (*max < 0 || d <= *max),
            Self::Assign(_, _, key) => {
                b.write(board, key, crate::engine::BlackboardValue::Number(d as f32));
                true
            }
        }
    }
}

#[derive(Debug)]
pub(in crate::parts) enum CharacterAction {
    Trait(bool),
    BoomberangLimit(bool),
    SearchBlockee,
    BlockMode(MotionMode),
    ChangeBlockMode(Option<MotionMode>),
    AssignSkill { from: String, to: String },
}

fn read_block_mode(n: &mut Object<'_>) -> Result<MotionMode> {
    one_of(
        n,
        "_blockMode",
        &[("WALK", MotionMode::Walk), ("FLY", MotionMode::Fly)],
        Data("require a motion mode"),
    )
}

pub(in crate::parts) fn block_mode(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mode = read_block_mode(n)?;
    on_character(n, CharacterAction::BlockMode(mode))
}

pub(in crate::parts) fn change_block_mode(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mode = if n.bool("_resetToDefault")? {
        n.ignore(Unused::Native, &["_blockMode"]);
        None
    } else {
        if matches!(site.board.int("block_mode"), Some(v) if !(0..=1).contains(&v)) {
            return Err(n.reject("block_mode", Data("require WALK or FLY")));
        }
        Some(read_block_mode(n)?)
    };
    Ok(Box::new(OnCharacter(
        target(n, "_target")?,
        CharacterAction::ChangeBlockMode(mode),
    )))
}

pub(in crate::parts) fn assign_skill(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let action = CharacterAction::AssignSkill {
        from: n.string("_sourceBlackboardKey")?.into(),
        to: n.string("_targetBlackboardKey")?.into(),
    };
    on_character(n, action)
}

#[derive(Debug)]
struct OnCharacter(ActionTargetType, CharacterAction);

pub(in crate::parts) fn on_character(
    node: &mut Object<'_>,
    action: CharacterAction,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(OnCharacter(target(node, "_targetType")?, action)))
}

impl ActionNode for OnCharacter {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.0).filter(|&id| b.is_character(id)) else {
            // 3375244/3374FBC succeed even without a trait; 333D5D8 needs a character.
            return matches!(self.1, CharacterAction::Trait(_));
        };
        match &self.1 {
            // 31A0568: a missing skill fails; a missing entry in its board writes one.
            CharacterAction::AssignSkill { from, to } => {
                if !b.has_skill(id) || board.is_none() {
                    return false;
                }
                let value = Fp::from_float(b.skill(id).board.number(from).unwrap_or(1.));
                b.write(
                    board,
                    to,
                    crate::engine::BlackboardValue::Number(value.as_float()),
                );
            }
            // 32F1428 / 2B536B8: block mode, not the character's own movement.
            CharacterAction::BlockMode(mode) => return b.unit(id).block.mode == *mode,
            // 333D344: reset never consults the board, including when it holds a mode.
            CharacterAction::ChangeBlockMode(mode) => {
                let mode = match mode.map(|m| b.board(board).int("block_mode").unwrap_or(m as i32))
                {
                    None => None,
                    Some(0) => Some(MotionMode::Walk),
                    Some(1) => Some(MotionMode::Fly),
                    _ => return false,
                };
                b.change_block_mode(id, mode);
            }
            CharacterAction::SearchBlockee => b.search_blockee_at_once(id),
            // 335903C: the non-reset path alone reads cnt.
            CharacterAction::BoomberangLimit(reset) => {
                use crate::parts::ability::boomberang;
                let Some(a) = boomberang::component(b, id) else {
                    return false;
                };
                let limit = (!reset).then(|| b.board(board).int("cnt").unwrap_or(1));
                boomberang::change_limit(b, &a, limit);
            }
            CharacterAction::Trait(true) => b.attach_trait(id),
            CharacterAction::Trait(false) => {
                for key in b.character_data(id).own_trait.clone() {
                    let a = b.unit(id).parts[key.0].clone();
                    b.detach_ability(&a);
                }
            }
        }
        true
    }
}

#[derive(Debug)]
struct UpdateAttack(ActionTargetType, i32, Option<i32>);

pub(in crate::parts) fn attack_max_target(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(UpdateAttack(
        target(n, "_targetType")?,
        n.int("_modeIndex")?,
        Some(n.int("_maxTarget")?),
    )))
}

pub(in crate::parts) fn modify_attack(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(UpdateAttack(
        target(n, "_targetType")?,
        n.int("_modeIndex")?,
        None,
    )))
}

impl ActionNode for UpdateAttack {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b
            .action_target(s, self.0)
            .filter(|&id| b.any_unit(id).is_some())
        else {
            return false;
        };
        let Some(values) = board.map(|bb| b.boards.get(bb)) else {
            return false;
        };
        if self.2.is_none() && values.entries().is_empty() {
            return false;
        }
        let values = values.clone();
        // 332DBA8, 2BD1588 / 2BD1038: update mode attacks, not the current replacement.
        for i in 0..b.unit(id).modes.len() {
            if self.1 >= 0 && self.1 as usize != i {
                continue;
            }
            if let Some(a) = b.unit(id).modes[i].attack.clone() {
                if let Some(default) = self.2 {
                    // 332DE34 / 2BD1188: AssignBlackboard, then UpdateSelector.
                    let n = values.int("max_target").unwrap_or(default);
                    let value = crate::engine::BlackboardValue::Number(n as f32);
                    b.assign_ability_board(&a, "max_target", value);
                    b.update_selector(&a);
                } else {
                    b.update_board(&a, &values);
                }
            }
        }
        true
    }
}

#[derive(Debug)]
enum TerrainAction {
    Route(ActionTargetType, MotionMode),
    DeathPollution(ActionTargetType, f32),
}

pub(in crate::parts) fn route_motion(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mode = one_of(
        n,
        "_motionMode",
        &[("WALK", MotionMode::Walk), ("FLY", MotionMode::Fly)],
        Data("require WALK or FLY"),
    )?;
    if site
        .board
        .int("motion")
        .is_some_and(|v| !matches!(v, 0 | 1))
    {
        return Err(n.reject("blackboard[motion]", Data("require WALK (0) or FLY (1)")));
    }
    Ok(Box::new(TerrainAction::Route(target(n, "_target")?, mode)))
}

pub(in crate::parts) fn death_pollution(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(TerrainAction::DeathPollution(
        target(n, "_sourceType")?,
        n.float("_rangeRadius")?,
    )))
}

impl ActionNode for TerrainAction {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match *self {
            Self::Route(target, mode) => {
                let Some(enemy) = b.action_target(s, target).filter(|&id| b.is_enemy(id)) else {
                    return false;
                };
                let mode = match b.board(board).int("motion") {
                    None => mode,
                    Some(0) => MotionMode::Walk,
                    Some(1) => MotionMode::Fly,
                    _ => return false,
                };
                // 335D6C8 reissues the path change even for the same mode.
                b.change_path(enemy, mode);
            }
            Self::DeathPollution(source, radius) => {
                if b.env(crate::parts::env::pollute::POLLUTED).is_none() {
                    return false;
                }
                let Some(id) = b.action_target(s, source) else {
                    return false;
                };
                let bb = b.board(board);
                let by = bb.int("extra_value").unwrap_or(0);
                if let Some(at) = b.root_tile(id).filter(|&at| b.is_water(at)) {
                    b.pollute_slowly(at, by);
                } else {
                    b.pollute_around(id, bb.number("range_radius").unwrap_or(radius), by);
                }
            }
        }
        true
    }
}

/// The entry that Knockback reads (327A4BC).
const FORCE: &str = "force";

#[derive(Debug)]
enum Push {
    Away(Option<i32>),
    Toward,
    Facing {
        turns: bool,
    },
    Cardinal {
        direction: i32,
        key: Option<String>,
        from_source: bool,
        force: i32,
        /// It takes speed from a MarblesLikeEnemy as well.
        rolls: bool,
    },
}

/// Knockback 327A3D8, DragTowardSource 327BA40, KnockBackWithCharacterDirection 327B344.
#[derive(Debug)]
struct Knockback {
    source: ActionTargetType,
    target: ActionTargetType,
    push: Push,
    forces: Forces,
}

pub(in crate::parts) fn knockback(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let less = node.int("_decreaseForceLevelWhenNotInDirection");
    let aimed = node
        .bool("_useSourceDirection")?
        .then_some(less)
        .transpose()?;
    push(node, site, Push::Away(aimed))
}

pub(in crate::parts) fn drag(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    push(node, site, Push::Toward)
}

pub(in crate::parts) fn directional_knockback(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let turns = !node.bool("_dontChangeFaceByDirection")?;
    push(node, site, Push::Facing { turns })
}

/// KnockBackWithDirection 327A8B8: reads the snapshot directly, never the buff's owner.
pub(in crate::parts) fn cardinal_knockback(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = if node.bool("_useDirectionFromBlackboard")? {
        Some(node.string("_directionKey")?.into())
    } else {
        node.ignore(Unused::Native, &["_directionKey"]);
        None
    };
    let kind = Push::Cardinal {
        direction: super::spatial::cardinal(node, true)?,
        key,
        from_source: node.bool("_useSourceDirection")?,
        force: node.int("_defaultForceLevel")?,
        rolls: false,
    };
    push(node, site, kind)
}
/// YmgpckKnockBackWithDirection 316B2F4
pub(in crate::parts) fn marbles_knockback(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    node.ignore(Unused::Native, &["needUpdateVelocity"]);
    let kind = Push::Cardinal {
        direction: super::spatial::cardinal(node, true)?,
        key: None,
        from_source: node.bool("_useSourceDirection")?,
        force: node.int("_defaultForceLevel")?,
        rolls: true,
    };
    push(node, site, kind)
}

fn push(node: &mut Object<'_>, site: &mut Site<'_, '_>, push: Push) -> Result<Box<dyn ActionNode>> {
    let (source, target) = if matches!(push, Push::Cardinal { .. }) {
        (ActionTargetType::Source, ActionTargetType::Target)
    } else {
        (target(node, "_source")?, target(node, "_target")?)
    };
    Ok(Box::new(Knockback {
        source,
        target,
        push,
        forces: site
            .t
            .forces(site.user.log, "pushForces", "pushForceZeroIndex")?,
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
        // 327B538/55C require a Character and an Enemy, not just two units.
        if matches!(self.push, Push::Facing { .. }) && !battle.is_character(source) {
            return false;
        }
        let default = match self.push {
            Push::Cardinal { force, .. } => force,
            _ => 0,
        };
        let more = battle.board(board).int(FORCE).unwrap_or(default);
        let level = battle.force_level(source, target, more);
        let mut force = self.forces.at(level);
        let (to, turns) = match self.push {
            Push::Cardinal {
                direction,
                ref key,
                from_source,
                ..
            } => {
                if force <= EPS {
                    return false;
                }
                let dir = if let Some(key) = key {
                    battle.board(board).int(key).unwrap_or(direction)
                } else if from_source {
                    let [a, z] = [source, target].map(|id| battle.root_position(id));
                    parse_direction((z[0] - a[0], z[1] - a[1]), 0.).into()
                } else {
                    direction
                };
                let Some(&to) = DIRECTIONS.get(dir as usize) else {
                    return false;
                };
                (to, true)
            }
            // 327B65C–6B4: no test of distance or alignment.
            Push::Facing { turns } => (
                DIRECTIONS[usize::from(battle.unit(source).direction)],
                turns,
            ),
            Push::Toward => {
                let [from, to] = [source, target].map(|id| battle.root_position(id));
                (nds((from[0] - to[0], from[1] - to[1])), false)
            }
            Push::Away(aimed) => {
                let [from, to] = [source, target].map(|id| battle.root_position(id));
                let away = (to[0] - from[0], to[1] - from[1]);
                let mut to = nds(away);
                if let Some(less) = aimed {
                    let own = battle.unit(source).direction;
                    if parse_direction(away, 0.) == own
                        && away.0 * away.0 + away.1 * away.1 > 0.0625
                    {
                        to = DIRECTIONS[usize::from(own)];
                    } else {
                        force = self.forces.at(level - less);
                    }
                }
                (to, true)
            }
        };
        if force <= EPS {
            return matches!(self.push, Push::Toward);
        }
        let mass = battle.unit(target).mass_level();
        battle.knock_back(target, to, force, turns);
        if matches!(self.push, Push::Cardinal { rolls: true, .. }) {
            // 316B6D4: the level before the mass is taken off.
            crate::parts::unit::bounce::lose_speed(battle, target, level + mass);
        }
        true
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
    let target = target?;
    let own = index.int()?;
    // `refuse_mode` checks one from the board or of another unit: both are only known when the node runs.
    if !default && !from_board && site.owns(target) {
        if let Ok(mode) = usize::try_from(own) {
            site.t.modes.push((index.path, mode));
        }
    }
    Ok(Box::new(SwitchMode {
        target,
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
        let Some(target) = battle
            .action_target(snapshot, self.target)
            .filter(|&id| battle.any_unit(id).is_some())
        else {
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
        let Some(mode) = mode.filter(|&i| battle.unit(target).other_mode(i).is_some()) else {
            return true;
        };
        battle.switch_ability_mode(
            target,
            mode,
            false,
            self.restart && battle.alive_or_reborn(target),
            false,
        )
    }
}

/// 3354FCC. Nothing else than a unit with a MultiSpineAnimator answers.
#[derive(Debug)]
struct SwitchSubSpineConfig {
    target: ActionTargetType,
    /// `None` draws one, never the first.
    index: Option<(Option<String>, i32)>,
}
pub(in crate::parts) fn switch_spine(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_target")?;
    let index = if node.bool("_defaultToRandom")? {
        node.ignore(Unused::Native, &["_indexKey", "_index"]);
        None
    } else {
        Some((optional_key(node, "_indexKey")?, node.int("_index")?))
    };
    Ok(Box::new(SwitchSubSpineConfig { target, index }))
}
/// How many skeletons its MultiSpineAnimator has.
fn spines(b: &BattleController, id: InstanceId) -> Option<usize> {
    Some(b.any_unit(id)?.combat.spines.as_ref()?.len())
}
impl ActionNode for SwitchSubSpineConfig {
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
        let target = battle.action_target(snapshot, self.target);
        let Some((id, count)) = target.and_then(|id| Some((id, spines(battle, id)?))) else {
            return false;
        };
        if count == 0 {
            battle.refuse_spine(id, "require the other skeletons of a token");
            return false;
        }
        let index = match &self.index {
            None => battle.random_imp().range_int(1, count as i32),
            Some((key, own)) => {
                let written = key.as_ref().and_then(|key| battle.board(board).int(key));
                written.unwrap_or(*own)
            }
        };
        battle.switch_spine(id, index);
        true
    }
}

/// 3350CCC.
#[derive(Debug)]
struct AssignSubSpineConfigIndexToBB {
    target: ActionTargetType,
    key: String,
}
pub(in crate::parts) fn assign_spine(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AssignSubSpineConfigIndexToBB {
        target: target(node, "_target")?,
        key: node.string("_indexKey")?.into(),
    }))
}
impl ActionNode for AssignSubSpineConfigIndexToBB {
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
        let target = battle.action_target(snapshot, self.target);
        let Some(id) = target.filter(|&id| spines(battle, id).is_some()) else {
            return false;
        };
        let index = BlackboardValue::Number(battle.unit(id).spine as f32);
        battle.write(board, &self.key, index);
        true
    }
}

#[derive(Debug)]
enum Selection {
    Count {
        floor: f32,
        key: String,
    },
    Cast {
        check: bool,
        fail_empty: bool,
    },
    Merge {
        check: bool,
        ready: bool,
        direct: bool,
    },
}

#[derive(Debug)]
struct WithSelector {
    from: ActionTargetType,
    at: ActionTargetType,
    name: String,
    exclude: Option<ActionTargetType>,
    action: Selection,
}
pub(in crate::parts) fn count_targets(
    v: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let action = Selection::Count {
        floor: v.float("_floorTargetCnt")?,
        key: v.string("_floorTargetCntKey")?.into(),
    };
    with_selector(v, action)
}

pub(in crate::parts) fn trigger_selected(
    v: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let action = Selection::Cast {
        check: v.bool("_checkCanUseAbilityFlag")?,
        fail_empty: v.bool("_returnFalseIfNoTarget")?,
    };
    with_selector(v, action)
}

/// TriggerAbilityUseSelectorMergeBB 3303FF4.
pub(in crate::parts) fn trigger_selected_merge(
    v: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let action = Selection::Merge {
        check: v.bool("_checkSrcCastable")?,
        ready: v.bool("_checkAbilityIsReady")?,
        direct: v.bool("_castDirectly")?,
    };
    with_selector(v, action)
}

fn with_selector(v: &mut Object<'_>, action: Selection) -> Result<Box<dyn ActionNode>> {
    let exclude = if matches!(action, Selection::Merge { direct: true, .. }) {
        v.ignore(Unused::Native, &["_excludeTarget", "_excludeTargetType"]);
        None
    } else if v.bool("_excludeTarget")? {
        Some(target(v, "_excludeTargetType")?)
    } else {
        v.ignore(Unused::Native, &["_excludeTargetType"]);
        None
    };
    Ok(Box::new(WithSelector {
        from: target(v, "_sourceType")?,
        at: target(v, "_targetType")?,
        name: if matches!(action, Selection::Merge { .. }) {
            v.word("_abilityName")?.unwrap_or_default()
        } else {
            v.string("_abilityName")?.into()
        },
        exclude,
        action,
    }))
}
impl ActionNode for WithSelector {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(from), Some(at)) = (b.action_target(s, self.from), b.action_target(s, self.at))
        else {
            return false;
        };
        if let Selection::Merge { check, .. } = self.action {
            use crate::entity::Flag;
            let Some(unit) = b.any_unit(from) else {
                return false;
            };
            // Entity.inAbnormalState 27B5DB0 includes silence but not disarm.
            if check
                && (unit.has(Flag::Silenced)
                    || unit.stunned()
                    || unit.has(Flag::Frozen)
                    || unit.has(Flag::Levitate)
                    || unit.has(Flag::Doze))
            {
                return false;
            }
        }
        if matches!(self.action, Selection::Cast { check: true, .. }) && !b.unit(from).can_attack()
        {
            return false;
        }
        let bb = b.board(board);
        let name = bb.text(ABILITY).unwrap_or(&self.name);
        if name.is_empty() {
            return false;
        }
        let Some(ability) = b.named_ability(from, name) else {
            return false;
        };
        let minimum = match &self.action {
            Selection::Count { key, floor } => Some(bb.number(key).unwrap_or(*floor)),
            Selection::Merge { .. } => {
                // 3304240: assign the full board before testing the selector or readiness.
                let destination = b.ability(&ability).board.clone();
                b.extend_board(&destination, &bb.clone());
                None
            }
            Selection::Cast { .. } => None,
        };
        let Some(selector) = b.ability_selector(&ability) else {
            return matches!(
                self.action,
                Selection::Cast {
                    fail_empty: false,
                    ..
                }
            );
        };
        if let Selection::Merge { ready, direct, .. } = self.action {
            if ready && !b.ready(&ability) {
                return false;
            }
            if direct {
                // 330433C: slot 35 is CastToTarget even on this path.
                b.cast_on(&ability, Some(at), None, true);
                return true;
            }
        }
        if let Some(exclude) = self.exclude {
            if !b.selector(&selector).class.can_exclude() {
                return false;
            }
            if let Some(id) = b.action_target(s, exclude) {
                b.exclude_target(&selector, id);
            }
        }
        let [x, y, _] = b.root_position(at);
        let input = b
            .selector(&selector)
            .ability
            .as_ref()
            .and_then(|a| b.input_target(a));
        let found = b
            .find_targets_at(&selector, (x, y), input)
            .unwrap_or_default();
        let enough = if let Some(minimum) = minimum {
            found.len() as f32 >= minimum
        } else {
            // 330355C: the exclusion spans every attempt; refused casts still count.
            let any = !found.is_empty();
            for id in found {
                b.cast_on(&ability, Some(id), None, true);
            }
            any || matches!(
                self.action,
                Selection::Merge { .. }
                    | Selection::Cast {
                        fail_empty: false,
                        ..
                    }
            )
        };
        if self.exclude.is_some() {
            b.clear_excluded(&selector);
        }
        enough
    }
}

#[derive(Debug)]
struct Expand(ActionTargetType, ActionTargetType, String);
pub(in crate::parts) fn expand(
    v: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Expand(
        target(v, "_ownerType")?,
        target(v, "_targetType")?,
        v.string("_rangeIdKey")?.into(),
    )))
}
impl ActionNode for Expand {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(owner), Some(id)) = (
            b.action_target(s, self.0).filter(|&x| b.is_character(x)),
            b.action_target(s, self.1).filter(|&x| b.unfinished(x)),
        ) else {
            return false;
        };
        let Some(r) = b
            .channel(owner, crate::engine::ability::Channel::Attack)
            .and_then(|a| b.ability_selector(&a))
            .and_then(|s| b.selector(&s).range.clone())
        else {
            return false;
        };
        let key = b.board(board).text(&self.2).unwrap_or_default().to_owned();
        b.add_range_pattern(&r, b.grid(id), &key)
    }
}
#[derive(Debug)]
struct AbilityRange {
    target: ActionTargetType,
    source: ActionTargetType,
    name: String,
    range: String,
    allow_missing: bool,
}
pub(in crate::parts) fn ability_range(
    v: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AbilityRange {
        target: target(v, "_target")?,
        source: target(v, "_source")?,
        name: v.word("_abilityName")?.unwrap_or_default(),
        range: v.word("_rangeId")?.unwrap_or_default(),
        allow_missing: v.bool("_allowNoRangeSelector")?,
    }))
}
impl ActionNode for AbilityRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 33001B8: the source is checked even though it supplies no range.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let character = |t| b.action_target(s, t).filter(|&id| b.is_character(id));
        let (Some(to), Some(_)) = (character(self.target), character(self.source)) else {
            return false;
        };
        let board = b.board(board);
        let key = board.text("range_id").unwrap_or(&self.range);
        let name = board.text("ability_name").unwrap_or(&self.name);
        if name.is_empty() || key.is_empty() {
            return false;
        }
        let Some(a) = b.named_ability(to, name) else {
            return false;
        };
        let range = b
            .ability_selector(&a)
            .and_then(|s| b.selector(&s).range.clone());
        if range.is_none() && !self.allow_missing {
            return false;
        }
        // 33005D8 keeps the other ability options; 3300698 passes fresh range options.
        let id = Some(key.into());
        b.ability_mut(&a).range.id = id.clone();
        if let Some(r) = range {
            b.update_range_options(&r, &crate::engine::RangeOptions { id, radius: 0. });
        }
        true
    }
}

#[derive(Debug)]
struct ModifyRange {
    target: ActionTargetType,
    source: ActionTargetType,
    specified: Option<i32>,
    current: bool,
    modes: Vec<i32>,
}
pub(in crate::parts) fn modify_range(
    v: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(ModifyRange {
        target: target(v, "_target")?,
        source: target(v, "_source")?,
        specified: v
            .bool("_useSpecifiedModeRangeId")?
            .then_some(v.int("_sourceMode")?),
        current: v.bool("_useCurrentModeRangeId")?,
        modes: crate::read::every(v.get("_modes")?.items()?.map(|m| m.int()))?,
    }))
}
impl ActionNode for ModifyRange {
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
        let character = |t| b.action_target(s, t).filter(|&id| b.is_character(id));
        let (Some(to), Some(from)) = (character(self.target), character(self.source)) else {
            return false;
        };
        let mode = self
            .specified
            .map(|n| n as usize)
            .or_else(|| self.current.then(|| b.unit(from).mode_index()));
        if mode.is_some_and(|mode| !b.usable_mode(from, mode)) {
            return false;
        }
        let key = if let Some(mode) = mode {
            b.mode_range_id(from, mode).cloned()
        } else {
            b.character_data(from).base_range.clone()
        };
        for &idx in &self.modes {
            if !b.usable_mode(to, idx as usize) {
                return false;
            }
            let Some(m) = b.unit(to).modes.get(idx as usize) else {
                continue;
            };
            let (Some(a), Some(t)) = (m.attack.clone(), m.trigger.as_ref()) else {
                continue;
            };
            let Some(r) = b
                .trigger(t)
                .selector
                .as_ref()
                .and_then(|s| b.selector(s).range.clone())
            else {
                continue;
            };
            let options = &mut b.ability_mut(&a).range;
            options.id = key.clone();
            let options = options.clone();
            b.update_range_options(&r, &options);
            b.range_changed(to);
        }
        true
    }
}

#[derive(Debug)]
enum Lookup {
    Named { name: String, load: bool },
    Current,
    Skill,
}

impl Lookup {
    fn named(n: &mut Object<'_>, load: &'static str) -> Result<Self> {
        Ok(Self::Named {
            name: n.string("_abilityName")?.into(),
            load: n.bool(load)?,
        })
    }
}

#[derive(Debug)]
enum Period {
    Reset,
    Fixed(Fp),
    Original,
    Board {
        own: bool,
        key: String,
        default: f32,
    },
}

#[derive(Debug)]
enum Command {
    Cooldown {
        period: Period,
        wait: bool,
        keep: bool,
    },
    InterruptCharacter {
        stop: bool,
    },
    Interrupt {
        event: bool,
        stop: bool,
    },
}

#[derive(Debug)]
struct OnAbility {
    owner: ActionTargetType,
    lookup: Lookup,
    command: Command,
}

pub(in crate::parts) fn cooldown(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let owner = target(n, "_ownerType")?;
    let lookup = if n.bool("_useSkillAbility")? {
        n.ignore(
            Unused::Native,
            &["_abilityName", "_loadAbilityFromBlackboard"],
        );
        Lookup::Skill
    } else {
        Lookup::named(n, "_loadAbilityFromBlackboard")?
    };
    let (period, keep) = if n.bool("_useNewPeriod")? {
        let period = if n.bool("_loadFromBlackboard")? {
            n.ignore(Unused::Native, &["_useOriginalCooldown"]);
            Period::Board {
                own: n.bool("_useAbilityBlackboard")?,
                key: super::optional_key(n, "_coolDownKey")?.unwrap_or_else(|| "cooldown".into()),
                default: n.float("_newPeriod")?,
            }
        } else {
            n.ignore(Unused::Native, &["_useAbilityBlackboard", "_coolDownKey"]);
            if n.bool("_useOriginalCooldown")? {
                n.ignore(Unused::Native, &["_newPeriod"]);
                Period::Original
            } else {
                Period::Fixed(Fp::from_float(n.float("_newPeriod")?))
            }
        };
        (period, n.bool("_keepPassedTime")?)
    } else {
        n.ignore(
            Unused::Native,
            &[
                "_useAbilityBlackboard",
                "_coolDownKey",
                "_loadFromBlackboard",
                "_useOriginalCooldown",
                "_newPeriod",
                "_keepPassedTime",
            ],
        );
        (Period::Reset, false)
    };
    Ok(Box::new(OnAbility {
        owner,
        lookup,
        command: Command::Cooldown {
            period,
            wait: n.bool("_waitFirstPeriod")?,
            keep,
        },
    }))
}

pub(in crate::parts) fn interrupt_character(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(OnAbility {
        owner: target(n, "_charFrom")?,
        lookup: Lookup::Named {
            name: n.string("_abilityName")?.into(),
            load: true,
        },
        command: Command::InterruptCharacter {
            stop: n.bool("_needStopAffect")?,
        },
    }))
}

pub(in crate::parts) fn interrupt(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let owner = target(n, "_ownerType")?;
    let lookup = if n.bool("_useCurrentAbility")? {
        n.ignore(
            Unused::Native,
            &[
                "_abilityName",
                "_loadFromBlackboard",
                "_useBlackboardCardUidAsOwner",
            ],
        );
        Lookup::Current
    } else {
        if n.bool("_useBlackboardCardUidAsOwner")? {
            return Err(n.reject(
                "_useBlackboardCardUidAsOwner",
                Abilities("require a direct ability owner"),
            ));
        }
        Lookup::named(n, "_loadFromBlackboard")?
    };
    let event = n.bool("_emitAttackFinishOnly")?;
    let stop = if event {
        n.ignore(Unused::Native, &["_stopAffect"]);
        false
    } else {
        n.bool("_stopAffect")?
    };
    Ok(Box::new(OnAbility {
        owner,
        lookup,
        command: Command::Interrupt { event, stop },
    }))
}

pub(super) fn parent_ability(b: &BattleController, s: &Snapshot) -> Option<AbilityRef> {
    b.buff_ability(s.buff?)?.lock(b).cloned()
}

impl ActionNode for OnAbility {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.owner) else {
            return false;
        };
        let ability = match &self.lookup {
            Lookup::Named { name, load } => {
                let name = if *load {
                    b.board(board).text(ABILITY).unwrap_or(name)
                } else {
                    name
                };
                // 31D82C8/27BA408: accept even an inactive attached ability.
                if matches!(self.command, Command::InterruptCharacter { .. })
                    && (!b.is_character(id) || name.is_empty())
                {
                    return false;
                }
                b.named_ability(id, name)
            }
            Lookup::Skill => b.has_skill(id).then(|| b.main_skill(id)),
            Lookup::Current => parent_ability(b, s),
        };
        let Some(a) = ability else {
            // 32FEFFC branches to success for a buff with no associated ability.
            return matches!(self.lookup, Lookup::Current) && s.buff.is_some();
        };
        match &self.command {
            // 332BCC0: only UpdateCooldown consults the new period and elapsed-time flag.
            Command::Cooldown { period, wait, keep } => {
                let new = match period {
                    Period::Reset => {
                        b.reset_cooldown(&a, *wait);
                        return true;
                    }
                    Period::Fixed(period) => *period,
                    Period::Original => b.cooldown(&a),
                    Period::Board { own, key, default } => {
                        let board = if *own {
                            Some(&b.ability(&a).board)
                        } else {
                            board
                        };
                        b.fp(board, key, *default)
                    }
                };
                b.update_cooldown(&a, new, *wait, *keep);
            }
            // 32FF028: Entity.Event 20, not the end of the skill.
            Command::Interrupt { event: true, .. } => {
                b.emit(UnitEvent::AttackFinished, id, Arg::Ability(a))
            }
            Command::Interrupt { stop: true, .. } | Command::InterruptCharacter { stop: true } => {
                b.stop_affect(&a)
            }
            Command::InterruptCharacter { stop: false } => {
                b.interrupt_ability(&a);
            }
            Command::Interrupt { .. } => return b.interrupt_ability(&a),
        }
        true
    }
}

#[derive(Debug)]
struct InterruptEnemy {
    from: ActionTargetType,
    reset: bool,
    check: bool,
}

pub(in crate::parts) fn interrupt_enemy(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(InterruptEnemy {
        from: target(n, "_enemyFrom")?,
        reset: n.bool("_resetCooldown")?,
        check: n.bool("_checkBuffAbility")?,
    }))
}

impl ActionNode for InterruptEnemy {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 31D7944 / 2B7E690: callbacks may replace either wrapper's last ability.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.from).filter(|&id| b.is_enemy(id)) else {
            return false;
        };
        let only = if self.check {
            parent_ability(b, s)
        } else {
            None
        };
        for channel in [Channel::Combat, Channel::Attack] {
            let slot = channel as usize;
            let Some(a) = b.enemy(id).last_abilities[slot].clone() else {
                continue;
            };
            if only.as_ref().is_some_and(|own| *own != a) {
                continue;
            }
            b.interrupt_ability(&a);
            if self.reset {
                if let Some(last) = b.enemy(id).last_abilities[slot].clone() {
                    b.reset_cooldown(&last, false);
                }
            }
        }
        true
    }
}

#[derive(Debug)]
struct Merge {
    keys: Vec<String>,
    reset: bool,
    exclude: Option<ActionTargetType>,
}

/// TriggerTokensAbility 3374384.
#[derive(Debug)]
struct TriggerTokens {
    owner: ActionTargetType,
    name: String,
    asks: bool,
}

pub(in crate::parts) fn trigger_tokens(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(TriggerTokens {
        owner: target(n, "_ownerType")?,
        name: n.word("_abilityName")?.unwrap_or_default(),
        asks: n.bool("_checkCanUseAblityFlag")?,
    }))
}

impl ActionNode for TriggerTokens {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(owner) = b
            .action_target(s, self.owner)
            .filter(|&id| b.is_character(id))
        else {
            return false;
        };
        let name = b
            .board(board)
            .text(ABILITY)
            .unwrap_or(&self.name)
            .to_owned();
        if name.is_empty() {
            return false;
        }
        // 3374560: snapshot before the first cast can change the list.
        let tokens: Vec<_> = b.token_or_host(owner).take(128).collect();
        let mut found = false;
        for id in tokens {
            if self.asks && !b.unit(id).can_attack() {
                return false;
            }
            if let Some(a) = b.named_ability(id, &name) {
                b.cast_direct(&a, None, true);
                found = true;
            }
        }
        found
    }
}

/// TriggerAbility 3302554 and TriggerAbilityMergeBB 33029EC.
#[derive(Debug)]
struct TriggerAbility {
    merge: Option<Merge>,
    owner: ActionTargetType,
    target: ActionTargetType,
    host: bool,
    /// The search name, unless the board has one (33027B8).
    name: Option<String>,
    /// `_castDirectly` bypasses CastToTarget.
    directly: bool,
    /// `_useCastResult`: a cast that is refused counts as a failure.
    counts: bool,
    /// `_notInterruptAbilityIfCasting`.
    waits: bool,
    active: bool,
    /// `_checkCanUseAblityFlag`.
    asks: bool,
}

pub(in crate::parts) fn trigger_ability(
    node: &mut Object<'_>,
    merge: bool,
) -> Result<Box<dyn ActionNode>> {
    let owner = target(node, "_ownerType")?;
    let to = target(node, "_targetType")?;
    let direct = node.bool("_castDirectly")?;
    let host = node.bool(if merge {
        "_useOwnerHost"
    } else {
        "_triggerHostAbility"
    })?;
    let active = node.bool("_useFirstActiveAbility")?;
    let waits = !merge && node.bool("_notInterruptAbilityIfCasting")?;
    let merge = if merge {
        let exclude = if !direct && node.bool("_excludeTarget")? {
            Some(target(node, "_excludeTargetType")?)
        } else {
            node.ignore(Unused::Native, &["_excludeTargetType"]);
            if direct {
                node.ignore(Unused::Native, &["_excludeTarget"]);
            }
            None
        };
        Some(Merge {
            keys: node.words("_assignBBKeys")?,
            reset: node.bool("_resetSelector")?,
            exclude,
        })
    } else {
        None
    };
    Ok(Box::new(TriggerAbility {
        active,
        merge,
        owner,
        target: to,
        host,
        name: node.word("_abilityName")?,
        directly: direct,
        counts: node.bool("_useCastResult")?,
        waits,
        asks: node.bool("_checkCanUseAblityFlag")?,
    }))
}

/// TryFindFirstAttachedAbility 27BA408.
pub(in crate::parts) fn attached(
    b: &BattleController,
    owner: InstanceId,
    name: &str,
    active: bool,
) -> Option<AbilityRef> {
    if !active {
        return b.named_ability(owner, name);
    }
    b.unit(owner)
        .attached
        .iter()
        .find(|a| {
            let a = b.ability(a);
            a.meta.name.as_ref() == name && b.coroutine_host_active(a.host)
        })
        .cloned()
}

#[derive(Debug)]
struct QueueTile {
    tile: ActionTargetType,
    owner: ActionTargetType,
    name: String,
    active: bool,
    ignore_range: bool,
}

pub(in crate::parts) fn queue_tile(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(QueueTile {
        tile: target(n, "_tileTargetType")?,
        owner: target(n, "_selectorOwnerType")?,
        name: n.word("_abilityName")?.unwrap_or_default(),
        active: n.bool("_useFirstActiveAbility")?,
        ignore_range: n.bool("_ignoreRangeCheck")?,
    }))
}

impl ActionNode for QueueTile {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// NecromancerAssignTargetTileToSelector 3362C50.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(target) = b.action_target(s, self.tile) else {
            return false;
        };
        let Some(owner) = b.action_target(s, self.owner) else {
            return false;
        };
        let Some(tile) = b.root_tile(target) else {
            return false;
        };
        let name = b.board(board).text(ABILITY).unwrap_or(&self.name);
        if name.is_empty() {
            return false;
        }
        let Some(ability) = attached(b, owner, name, self.active) else {
            return true; // 3362E38: unlike a missing selector, a missing ability succeeds.
        };
        b.ability_selector(&ability).is_some_and(|sel| {
            crate::parts::target::tile::necromancer::push(b, &sel, tile, self.ignore_range)
        })
    }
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
        let Some(owner) = battle
            .action_target(snapshot, self.owner)
            .filter(|&id| battle.any_unit(id).is_some())
        else {
            return false;
        };
        let owner = if self.merge.is_none() && self.host && battle.is_character(owner) {
            battle
                .first_character(battle.character_data(owner).linked)
                .unwrap_or(owner)
        } else {
            owner
        };
        if self.asks && !battle.unit(owner).can_attack() {
            return false;
        }
        let target = battle.action_target(snapshot, self.target);
        let written = battle.board(board).text(ABILITY);
        let Some(name) = written
            .or(self.name.as_deref())
            .filter(|name| !name.is_empty())
        else {
            return false;
        };
        let owner = if self.merge.is_some() && self.host {
            let Some(host) = battle.fetch_host(owner) else {
                return false;
            };
            host
        } else {
            owner
        };
        let Some(ability) = attached(battle, owner, name, self.active) else {
            return false;
        };
        if self.waits && battle.ability(&ability).cast.active {
            return false;
        }
        let mut excluded = None;
        if let Some(merge) = &self.merge {
            let destination = battle.ability(&ability).board.clone();
            if merge.keys.is_empty() {
                battle.extend_board(&destination, &battle.board(board).clone());
            } else {
                for key in &merge.keys {
                    if let Some((_, value)) = battle
                        .board(board)
                        .entries()
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    {
                        battle.write(Some(&destination), key, value.clone());
                    }
                }
            }
            let selector = battle.ability_selector(&ability);
            if let Some(s) = selector.as_ref().filter(|_| merge.reset) {
                battle.bind_selector(s, &battle.targeting(&ability), None);
            }
            if let Some(kind) = merge.exclude {
                let Some(s) = selector.filter(|s| battle.selector(s).class.can_exclude()) else {
                    return false;
                };
                if let Some(id) = battle.action_target(snapshot, kind) {
                    battle.exclude_target(&s, id);
                }
                excluded = Some(s);
            }
        }
        let casts = if self.directly {
            battle.cast_direct(&ability, None, true)
        } else {
            battle.cast_on(&ability, target, None, true)
        };
        if let Some(s) = excluded {
            battle.clear_excluded(&s);
        }
        casts || !self.counts
    }
}

/// RandomCastAbility 328737C: one of its TriggerAbility nodes, whose result it returns.
#[derive(Debug)]
struct RandomCast(Vec<Box<dyn ActionNode>>);

pub(in crate::parts) fn random_cast(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let list = node.get("_abilities")?;
    if list.value.is_null() {
        return Ok(Box::new(RandomCast(Vec::new())));
    }
    let nodes = crate::read::every(list.indexed()?.map(|entry| {
        let mut entry = entry.object()?;
        let node = trigger_ability(&mut entry, false);
        entry.close();
        node
    }))?;
    Ok(Box::new(RandomCast(nodes)))
}

impl ActionNode for RandomCast {
    // 3287314.
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        node: NodeRef<'_>,
        board: Option<&BoardRef>,
        kind: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        // 3287504: an empty list gives none, and a single entry comes without a draw.
        b.random_imp()
            .uniform(&self.0)
            .is_some_and(|chosen| chosen.execute(b, node, board, kind, s))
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
        battle.rally_reborn(id, false)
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

/// InterruptCharacterAttack 31D7BD4. InterruptIfNot's result does not gate either cooldown update.
#[derive(Debug)]
struct InterruptAttack {
    who: ActionTargetType,
    force: bool,
    reset: bool,
    clear: bool,
}
pub(in crate::parts) fn interrupt_attack(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(InterruptAttack {
        who: target(o, "_charFrom")?,
        force: o.bool("_forceUseCharacterAttack")?,
        reset: o.bool("_resetCD")?,
        clear: o.bool("_resetAndClearCD")?,
    }))
}
impl ActionNode for InterruptAttack {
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
        let Some(id) = b
            .action_target(s, self.who)
            .filter(|&id| b.is_character(id))
        else {
            return false;
        };
        let kind = if !self.force && b.in_combat(id) {
            Channel::Combat
        } else {
            Channel::Attack
        };
        let Some(a) = b.channel(id, kind) else {
            return false;
        };
        b.interrupt_ability(&a);
        if self.reset {
            b.end_cooldown(&a, crate::entity::FinishReason::Interrupted, true);
        }
        if self.clear {
            b.reset_cooldown(&a, false);
        }
        true
    }
}

/// SpShowBuff 31C03B4. CheckCharSkillAffecting also reads this display state.
#[derive(Debug)]
struct SpShowBuff {
    target: ActionTargetType,
    key: Option<String>,
    countdown: Option<bool>,
}

pub(in crate::parts) fn sp_show_buff(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = if node.bool("_isSelf")? {
        node.ignore(Unused::Native, &["_spShowBuffKey"]);
        None
    } else {
        Some(super::optional_key(node, "_spShowBuffKey")?.unwrap_or_default())
    };
    let countdown = match node.string("_advancedShowType")? {
        "NONE" => Some(node.bool("_isSkillCountDown")?),
        "USE_BLACKBOARD_DELTA_AS_RATIO" | "USE_BLACKBOARD_DELTA_AS_ADDTION" => {
            node.ignore(Unused::Native, &["_isSkillCountDown"]);
            None
        }
        _ => return Err(node.reject("_advancedShowType", Data("require an SP display mode"))),
    };
    Ok(Box::new(SpShowBuff {
        target: target(node, "_targetType")?,
        key,
        countdown,
    }))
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
        let Some(id) = battle
            .action_target(snapshot, self.target)
            .filter(|&id| battle.any_unit(id).is_some())
        else {
            return false;
        };
        let buff = match &self.key {
            Some(key) => battle
                .enabled_buffs(id, key, crate::engine::By::Anyone)
                .next(),
            None => snapshot.buff,
        };
        battle.set_sp_showed_buff(id, buff, self.countdown);
        true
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

/// KillCharacterOnTileIfExists 334176C.
#[derive(Debug)]
struct KillOnTile {
    target: ActionTargetType,
    trace: bool,
    skip_clear: bool,
    no_source: bool,
    skip_reborn: bool,
}

pub(in crate::parts) fn kill_on_tile(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(KillOnTile {
        target: target(o, "_targetType")?,
        trace: o.bool("_useProjectileTraceMapPos")?,
        skip_clear: o.bool("_skipClearCharacterIfExists")?,
        no_source: o.bool("_noSource")?,
        skip_reborn: o.bool("_skipReborn")?,
    }))
}

impl ActionNode for KillOnTile {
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
        let tile = if self.trace {
            s.projectile
                .and_then(|id| b.shot(id).trace_at)
                .map(|(x, y)| crate::stage::GridPosition::from_vector_position(x, y))
                .filter(|&at| b.map().contains(at))
        } else {
            b.action_target(s, self.target)
                .and_then(|id| b.root_tile(id))
        };
        let Some(tile) = tile else { return false };
        if !self.skip_clear {
            b.clear_characters(tile);
        }
        // 3341A28: read the slot again after ClearCharacterIfExists.
        if let Some(id) = b.bottom(tile).filter(|&id| b.alive(id)) {
            b.suicide(id, self.no_source, self.skip_reborn);
        }
        true
    }
}

/// InstantKill 322B0C8.
#[derive(Debug)]
struct InstantKill {
    /// None is the source of the list (`_killSource`).
    target: Option<ActionTargetType>,
    end: End,
    rally: Option<bool>,
}

pub(in crate::parts) fn instant_kill(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let rally = if node.bool("_withdrawIfRallyPoint")? {
        Some(node.bool("_resultIfInRallyPointMode")?)
    } else {
        node.ignore(Unused::Native, &["_resultIfInRallyPointMode"]);
        None
    };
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
    Ok(Box::new(InstantKill { target, end, rally }))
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
        if let Some(result) = self.rally.filter(|_| battle.is_rally(id)) {
            return if battle.character(id).category == 2 {
                result
            } else {
                battle.withdraw(id, false, false, true)
            };
        }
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
struct HolderHeight {
    target: ActionTargetType,
    offset: f32,
    offset_key: String,
    duration: f32,
    duration_key: String,
}

pub(in crate::parts) fn holder_height(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    if n.bool("_useGlobalPos")? {
        return Err(n.reject("_useGlobalPos", Data("require local graphic holder height")));
    }
    n.ignore(Unused::Battle, &["_audioSignalOnStop"]);
    Ok(Box::new(HolderHeight {
        target: target(n, "_target")?,
        offset: n.float("_offset")?,
        offset_key: n.string("_OffsetKey")?.into(),
        duration: n.float("_duration")?,
        duration_key: n.string("_durationKey")?.into(),
    }))
}

impl ActionNode for HolderHeight {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 3353644: resolve both values from the live board, then dispatch to the holder.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        b.set_graphic_holder_height(
            id,
            b.fp(board, &self.offset_key, self.offset),
            b.fp(board, &self.duration_key, self.duration),
        );
        true
    }
}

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

/// EnemyFallDown 334BD7C.
#[derive(Debug)]
struct EnemyFallDown {
    target: ActionTargetType,
    /// `_exceptDisappearedEnemy`.
    spares: bool,
}

pub(in crate::parts) fn enemy_fall_down(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, spares) = (
        target(node, "_target"),
        node.bool("_exceptDisappearedEnemy"),
    );
    Ok(Box::new(EnemyFallDown {
        target: target?,
        spares: spares?,
    }))
}

impl ActionNode for EnemyFallDown {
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
        let target = battle.action_target(snapshot, self.target);
        let Some(id) = target.filter(|&id| battle.is_enemy(id)) else {
            return false;
        };
        if self.spares && battle.unit(id).disappeared {
            return false;
        }
        // 334BF24: whether it falls does not matter.
        if let Some(tile) = battle.root_tile(id) {
            battle.fall_down(id, tile, MotionMode::Walk);
        }
        true
    }
}

/// The entry that SwitchSide reads (334B27C).
const SIDE: &str = "value";
/// Of SideType (cs 1022279), those that a unit can be on.
pub(super) const SIDES: [(&str, BattleSide); 3] = [
    ("ALLY", BattleSide::Ally),
    ("ENEMY", BattleSide::Enemy),
    ("NEUTRAL", BattleSide::Neutral),
];

/// SwitchSide 334B168.
#[derive(Debug)]
struct SwitchSide {
    mark: bool,
    target: ActionTargetType,
    side: BattleSide,
}

pub(in crate::parts) fn switch_side(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let side = one_of(node, "_sideType", &SIDES, Data("require one side"));
    node.ignore(crate::read::Unused::Battle, &["_alwaysShowEnemyHp"]);
    let mark = node.bool("_markEnemyKilled");
    let written = site.board.int(SIDE);
    if written.is_some_and(|written| BattleSide::from_mask(written).is_none()) {
        return Err(node.reject(
            "_sideType",
            Data("require an entry `value` that is one side"),
        ));
    }
    Ok(Box::new(SwitchSide {
        mark: mark?,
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
            if battle.is_enemy(id) && self.mark {
                battle.mark_enemy_killed(battle.current_sid(), id, false);
                battle.enemy_mut(id).unharmful = true;
            }
        }
        true
    }
}

/// TriggerAttackRangeUpdate 32193F4.
#[derive(Debug)]
struct TriggerAttackRangeUpdate(ActionTargetType);

pub(in crate::parts) fn trigger_range_update(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(TriggerAttackRangeUpdate(target(node, "_target")?)))
}

impl ActionNode for TriggerAttackRangeUpdate {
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
        let Some(id) = battle.action_target(snapshot, self.0) else {
            return false;
        };
        battle.range_changed(id);
        true
    }
}
